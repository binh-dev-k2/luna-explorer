//! Updates: fetches a JSON manifest (`{"version", "url", "sha256", "package_url", "package_sha256"}`),
//! prefers the `.zip` package containing all 3 binaries (falling back to standalone `url` for legacy
//! manifests), stops any resident `luna-launcher.exe` in the target folder, swaps binaries via
//! [`swap_batch`] with `.old` backup and rollback on error, and supports helper self-repair.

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

/// Base release download URL for versioned manifests and assets.
const RELEASES_BASE: &str = "https://github.com/binh-dev-k2/luna-explorer/releases";

/// Where releases publish the manifest.
pub const MANIFEST_URL: &str =
    "https://github.com/binh-dev-k2/luna-explorer/releases/latest/download/latest.json";

/// Binaries packaged together in `luna-<version>.zip` and swapped as a single update.
pub const BINS: [&str; 3] = ["luna.exe", "luna-admin.exe", "luna-launcher.exe"];
pub const HELPERS: [&str; 2] = ["luna-admin.exe", "luna-launcher.exe"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub package_url: Option<String>,
    pub package_sha256: Option<String>,
}

impl Manifest {
    /// Prefers the full multi-binary `package_*` asset when present, else falls back to `url`/`sha256`.
    pub fn target(&self) -> (&str, &str) {
        match (self.package_url.as_deref(), self.package_sha256.as_deref()) {
            (Some(u), Some(h)) => (u, h),
            _ => (&self.url, &self.sha256),
        }
    }
}

pub fn version_manifest_url(version: &str) -> String {
    let v = version.trim().trim_start_matches('v');
    format!("{RELEASES_BASE}/download/v{v}/latest.json")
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

fn valid_url(u: &str) -> bool {
    u.starts_with("https://") || u.starts_with("file:///")
}

fn valid_hex(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn parse_manifest(json: &str) -> Option<Manifest> {
    let version = field(json, "version")?;
    let url = field(json, "url")?;
    let sha256 = field(json, "sha256")?.to_ascii_lowercase();
    if version.is_empty() || !valid_url(&url) || !valid_hex(&sha256) {
        return None;
    }
    let (package_url, package_sha256) =
        match (field(json, "package_url"), field(json, "package_sha256")) {
            (Some(pu), Some(ph)) if valid_url(&pu) && valid_hex(&ph) => {
                (Some(pu), Some(ph.to_ascii_lowercase()))
            }
            _ => (None, None),
        };
    Some(Manifest {
        version,
        url,
        sha256,
        package_url,
        package_sha256,
    })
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

static NEXT_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn next_tmp_seq() -> u64 {
    NEXT_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn fetch_manifest(manifest_url: &str) -> Result<Manifest, CoreError> {
    let tmp = std::env::temp_dir().join(format!(
        "luna-manifest-{}-{}.json",
        std::process::id(),
        next_tmp_seq()
    ));
    let _guard = TempFileGuard(tmp.clone());
    download(manifest_url, &tmp)?;
    let text = std::fs::read_to_string(&tmp).unwrap_or_default();
    parse_manifest(&text).ok_or_else(|| CoreError::InvalidPath(manifest_url.to_owned()))
}

/// Fetches the manifest; `Some` when it offers a version newer than `current`.
pub fn check(manifest_url: &str, current: &str) -> Result<Option<Manifest>, CoreError> {
    let m = fetch_manifest(manifest_url)?;
    Ok(is_newer(&m.version, current).then_some(m))
}

fn old_path(bin: &Path) -> PathBuf {
    bin.with_extension("old")
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn is_zip_url(url: &str) -> bool {
    url.split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase()
        .ends_with(".zip")
}

fn rollback_backups(backups: &[(PathBuf, PathBuf)]) {
    for (dst, old) in backups.iter().rev() {
        let _ = std::fs::rename(old, dst);
    }
}

pub(crate) fn swap_batch(dir: &Path, staged: &Path, names: &[&str]) -> Result<(), CoreError> {
    let shown = |p: &Path| p.to_string_lossy().into_owned();
    let mut backups: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(names.len());
    for name in names {
        let dst = dir.join(name);
        let old = old_path(&dst);
        let _ = std::fs::remove_file(&old);
        if dst.exists() {
            if std::fs::rename(&dst, &old).is_err() {
                rollback_backups(&backups);
                return Err(CoreError::AccessDenied(shown(&dst)));
            }
            backups.push((dst, old));
        }
    }
    let mut placed: Vec<PathBuf> = Vec::with_capacity(names.len());
    for name in names {
        let src = staged.join(name);
        let dst = dir.join(name);
        if std::fs::rename(&src, &dst).is_err() {
            for p in &placed {
                let _ = std::fs::remove_file(p);
            }
            rollback_backups(&backups);
            return Err(CoreError::AccessDenied(shown(&dst)));
        }
        placed.push(dst);
    }
    Ok(())
}

/// Helper binaries missing alongside `exe` (can happen right after upgrading from v0.1.0).
pub fn missing_helpers(exe: &Path) -> Vec<&'static str> {
    let Some(dir) = exe.parent() else {
        return Vec::new();
    };
    HELPERS
        .iter()
        .copied()
        .filter(|name| !dir.join(name).is_file())
        .collect()
}

fn prepare_stage(dir: &Path) -> Result<(PathBuf, TempDirGuard), CoreError> {
    // Keep staging inside `dir` so final `rename` calls stay on the same filesystem/volume.
    let stage = dir.join(format!(
        ".luna-update-{}-{}",
        std::process::id(),
        next_tmp_seq()
    ));
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage)
        .map_err(|_| CoreError::AccessDenied(stage.to_string_lossy().into_owned()))?;
    Ok((stage.clone(), TempDirGuard(stage)))
}

fn download_verified(url: &str, expected_sha256: &str, dest: &Path) -> Result<(), CoreError> {
    download(url, dest)?;
    if sha256_file(dest).as_deref() != Some(expected_sha256) {
        return Err(CoreError::InvalidPath(format!("{url} (checksum mismatch)")));
    }
    Ok(())
}

fn stage_zip_bins(url: &str, sha: &str, stage: &Path, bins: &Path) -> Result<(), CoreError> {
    let payload = stage.join("payload");
    download_verified(url, sha, &payload)?;
    crate::archive::extract_into(&payload, bins)?;
    for name in BINS {
        let p = bins.join(name);
        if !p.is_file() || std::fs::metadata(&p).is_ok_and(|md| md.len() == 0) {
            return Err(CoreError::InvalidPath(format!("{url} (missing {name})")));
        }
    }
    Ok(())
}

/// Downloads `m`, verifies SHA-256, extracts ZIP releases (or stages single `.exe` payloads), stops
/// a running `luna-launcher.exe` in the target folder, swaps all binaries with rollback, and restarts
/// the launcher if it was running.
pub fn apply(m: &Manifest, exe: &Path) -> Result<(), CoreError> {
    let dir = exe
        .parent()
        .ok_or_else(|| CoreError::InvalidPath(exe.to_string_lossy().into_owned()))?;
    let (stage, _guard) = prepare_stage(dir)?;
    let bins = stage.join("bins");
    let (url, sha) = m.target();
    let targets: &[&str] = if is_zip_url(url) {
        stage_zip_bins(url, sha, &stage, &bins)?;
        &BINS
    } else {
        std::fs::create_dir_all(&bins)
            .map_err(|_| CoreError::AccessDenied(bins.to_string_lossy().into_owned()))?;
        let one = bins.join("luna.exe");
        download_verified(url, sha, &one)?;
        &BINS[..1]
    };

    let restart_launcher =
        targets.contains(&"luna-launcher.exe") && crate::autostart::stop_resident(Some(dir));
    let res = swap_batch(dir, &bins, targets);
    if restart_launcher {
        crate::autostart::start_resident(&dir.join("luna-launcher.exe"));
    }
    res
}

/// Downloads the release package matching `current` and installs any missing helper binaries beside
/// `exe` using [`swap_batch`] without disturbing the running `luna.exe`.
pub fn repair_helpers(
    manifest_url: &str,
    current: &str,
    exe: &Path,
) -> Result<Vec<&'static str>, CoreError> {
    let missing = missing_helpers(exe);
    if missing.is_empty() {
        return Ok(missing);
    }
    let dir = exe
        .parent()
        .ok_or_else(|| CoreError::InvalidPath(exe.to_string_lossy().into_owned()))?;
    let m = fetch_manifest(manifest_url)?;
    if m.version.trim().trim_start_matches('v') != current.trim().trim_start_matches('v') {
        return Err(CoreError::InvalidPath(format!(
            "{manifest_url} (expected v{current}, got v{})",
            m.version
        )));
    }
    let (Some(pkg_url), Some(pkg_sha)) = (m.package_url.as_deref(), m.package_sha256.as_deref())
    else {
        return Err(CoreError::InvalidPath(format!(
            "{manifest_url} (missing package_url)"
        )));
    };
    if !is_zip_url(pkg_url) {
        return Err(CoreError::InvalidPath(format!(
            "{pkg_url} (expected zip package)"
        )));
    }
    let (stage, _guard) = prepare_stage(dir)?;
    let bins = stage.join("bins");
    stage_zip_bins(pkg_url, pkg_sha, &stage, &bins)?;
    swap_batch(dir, &bins, &missing)?;
    Ok(missing)
}

/// Deletes the previous version files left by [`apply`] (call at startup).
pub fn cleanup(exe: &Path) {
    let Some(dir) = exe.parent() else {
        let _ = std::fs::remove_file(old_path(exe));
        return;
    };
    for name in BINS {
        let _ = std::fs::remove_file(old_path(&dir.join(name)));
    }
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
