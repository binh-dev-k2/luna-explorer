//! Updates: a small JSON manifest (`{"version": "...", "url": "...", "sha256": "..."}`) is
//! fetched from the release page; a newer exe is downloaded, its SHA-256 checked, and swapped
//! in place (the running exe is renamed to `luna.old`, removed on the next start).

use std::path::{Path, PathBuf};

use crate::path::to_wide_z;
use crate::CoreError;
use windows::core::PCWSTR;
use windows::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash,
    BCryptHashData, BCryptOpenAlgorithmProvider, BCRYPT_ALG_HANDLE, BCRYPT_HASH_HANDLE,
    BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS, BCRYPT_SHA256_ALGORITHM,
};
use windows::Win32::System::Com::Urlmon::URLDownloadToFileW;

/// Where releases publish the manifest.
pub const MANIFEST_URL: &str =
    "https://github.com/binh-dev-k2/luna-explorer/releases/latest/download/latest.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    pub url: String,
    pub sha256: String,
}

/// String value of `"key": "value"` in a flat JSON object (enough for the manifest).
fn field(json: &str, key: &str) -> Option<String> {
    let at = json.find(&format!("\"{key}\""))?;
    let rest = &json[at + key.len() + 2..];
    let rest = rest
        .trim_start()
        .strip_prefix(':')?
        .trim_start()
        .strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

pub fn parse_manifest(json: &str) -> Option<Manifest> {
    let m = Manifest {
        version: field(json, "version")?,
        url: field(json, "url")?,
        sha256: field(json, "sha256")?.to_ascii_lowercase(),
    };
    let hex = m.sha256.len() == 64 && m.sha256.bytes().all(|b| b.is_ascii_hexdigit());
    let https = m.url.starts_with("https://") || m.url.starts_with("file:///");
    (hex && https && !m.version.is_empty()).then_some(m)
}

/// `true` when `candidate` is a higher dotted version than `current` ("0.10.0" > "0.9.1").
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim_start_matches('v')
            .split('.')
            .map(|p| {
                p.chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
            })
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parse(candidate), parse(current));
    let n = a.len().max(b.len());
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    (0..n)
        .map(|i| at(&a, i).cmp(&at(&b, i)))
        .find(|o| o.is_ne())
        .is_some_and(std::cmp::Ordering::is_gt)
}

fn download(url: &str, dest: &Path) -> Result<(), CoreError> {
    let wurl = to_wide_z(url);
    let wdest = to_wide_z(&dest.to_string_lossy());
    // SAFETY: Blocking download on a worker thread into a local file; strings are NUL-terminated.
    unsafe { URLDownloadToFileW(None, PCWSTR(wurl.as_ptr()), PCWSTR(wdest.as_ptr()), 0, None) }
        .map_err(|e| CoreError::Win32 {
            code: e.code().0 as u32,
            path: url.to_owned(),
        })
}

/// Lowercase hex SHA-256 of a file.
pub fn sha256_file(path: &Path) -> Option<String> {
    let data = std::fs::read(path).ok()?;
    let mut alg = BCRYPT_ALG_HANDLE::default();
    let mut hash = BCRYPT_HASH_HANDLE::default();
    let mut out = [0u8; 32];
    // SAFETY: Standard CNG hashing with handles closed below.
    unsafe {
        BCryptOpenAlgorithmProvider(
            &raw mut alg,
            BCRYPT_SHA256_ALGORITHM,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .ok()
        .ok()?;
        let ok = BCryptCreateHash(alg, &raw mut hash, None, None, 0).is_ok()
            && BCryptHashData(hash, &data, 0).is_ok()
            && BCryptFinishHash(hash, &mut out, 0).is_ok();
        let _ = BCryptDestroyHash(hash);
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
        if !ok {
            return None;
        }
    }
    Some(out.iter().map(|b| format!("{b:02x}")).collect())
}

/// Fetches the manifest; `Some` when it offers a version newer than `current`.
pub fn check(manifest_url: &str, current: &str) -> Result<Option<Manifest>, CoreError> {
    let tmp = std::env::temp_dir().join(format!("luna-manifest-{}.json", std::process::id()));
    download(manifest_url, &tmp)?;
    let text = std::fs::read_to_string(&tmp).unwrap_or_default();
    let _ = std::fs::remove_file(&tmp);
    let m = parse_manifest(&text).ok_or_else(|| CoreError::InvalidPath(manifest_url.to_owned()))?;
    Ok(is_newer(&m.version, current).then_some(m))
}

fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("old")
}

/// Downloads `m`, verifies it and swaps it in for `exe` (takes effect on the next start).
pub fn apply(m: &Manifest, exe: &Path) -> Result<(), CoreError> {
    let new = exe.with_extension("new");
    download(&m.url, &new)?;
    if sha256_file(&new).as_deref() != Some(m.sha256.as_str()) {
        let _ = std::fs::remove_file(&new);
        return Err(CoreError::InvalidPath(format!(
            "{} (checksum mismatch)",
            m.url
        )));
    }
    let shown = |p: &Path| p.to_string_lossy().into_owned();
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    // A running exe can be renamed but not overwritten.
    std::fs::rename(exe, &old).map_err(|_| CoreError::AccessDenied(shown(exe)))?;
    if std::fs::rename(&new, exe).is_err() {
        // Put the original back so the app keeps working.
        let _ = std::fs::rename(&old, exe);
        return Err(CoreError::AccessDenied(shown(exe)));
    }
    Ok(())
}

/// Deletes the previous version left by [`apply`] (call at startup).
pub fn cleanup(exe: &Path) {
    let _ = std::fs::remove_file(old_path(exe));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_manifests_and_compares_versions() {
        let json = r#"{ "version": "0.2.0", "url": "https://x/luna.exe",
            "sha256": "ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789" }"#;
        let m = parse_manifest(json).unwrap();
        assert_eq!(m.version, "0.2.0");
        assert!(m.sha256.starts_with("abcdef"));
        assert!(parse_manifest(r#"{"version":"1","url":"http://x","sha256":"00"}"#).is_none());
        assert!(is_newer("0.10.0", "0.9.1"));
        assert!(is_newer("v1.0", "0.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1", "0.1.1"));
    }

    #[test]
    fn checks_and_applies_from_local_files() {
        let tmp = tempfile::tempdir().unwrap();
        let payload = tmp.path().join("luna-new.exe");
        std::fs::write(&payload, b"new version").unwrap();
        let hash = sha256_file(&payload).unwrap();
        assert_eq!(hash.len(), 64);
        let url = |p: &Path| format!("file:///{}", p.to_string_lossy().replace('\\', "/"));
        let manifest = tmp.path().join("latest.json");
        let body = format!(
            r#"{{"version":"9.0.0","url":"{}","sha256":"{hash}"}}"#,
            url(&payload)
        );
        std::fs::write(&manifest, body).unwrap();
        let m = check(&url(&manifest), "0.1.0").unwrap().expect("newer");
        assert_eq!(check(&url(&manifest), "9.0.0").unwrap(), None);
        let exe = tmp.path().join("luna.exe");
        std::fs::write(&exe, b"old version").unwrap();
        apply(&m, &exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new version");
        assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"old version");
        cleanup(&exe);
        assert!(!old_path(&exe).exists());
        let bad = Manifest {
            sha256: "0".repeat(64),
            ..m
        };
        assert!(apply(&bad, &exe).is_err(), "checksum mismatch is refused");
        assert_eq!(
            std::fs::read(&exe).unwrap(),
            b"new version",
            "exe untouched"
        );
    }
}
