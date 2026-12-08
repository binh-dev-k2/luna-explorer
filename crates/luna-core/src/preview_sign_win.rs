//! WinVerifyTrust (embedded + Catalog) & PE version resource helpers for [`crate::preview_sign`].

use std::ffi::c_void;
use std::fs::File;
use std::os::windows::io::AsRawHandle;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{FILETIME, HANDLE, HWND};
use windows::Win32::Security::Cryptography::Catalog::{
    CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2,
    CryptCATAdminEnumCatalogFromHash, CryptCATAdminReleaseCatalogContext,
    CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext, CATALOG_INFO,
};
use windows::Win32::Security::Cryptography::{CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE};
use windows::Win32::Security::WinTrust::{
    WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData,
    WinVerifyTrust, DRIVER_ACTION_VERIFY, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_CATALOG_INFO,
    WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_DATA_UICONTEXT, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_CATALOG, WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE,
    WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};

use super::{classify_wintrust_status, TrustState};
use crate::path::to_wide_z;

pub(super) fn verify_trust_offline(path: &str) -> (TrustState, String, String) {
    let (mut state, mut pub_name, mut signed_at) = verify_embedded(path);
    if matches!(state, TrustState::Unsigned) {
        if let Some((c_state, c_pub, c_time)) = verify_catalog(path) {
            state = c_state;
            if !c_pub.is_empty() {
                pub_name = c_pub;
            }
            if !c_time.is_empty() {
                signed_at = c_time;
            }
        }
    }
    (state, pub_name, signed_at)
}

fn verify_embedded(path: &str) -> (TrustState, String, String) {
    let wide = to_wide_z(path);
    let mut fi = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(wide.as_ptr()),
        ..Default::default()
    };
    let mut wtd = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &raw mut fi },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_REVOCATION_CHECK_NONE | WTD_CACHE_ONLY_URL_RETRIEVAL,
        dwUIContext: WINTRUST_DATA_UICONTEXT(0),
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: Standard offline WinVerifyTrust verify + close cycle with live local structs.
    unsafe {
        let code = WinVerifyTrust(
            HWND(std::ptr::null_mut()),
            &raw mut action,
            (&raw mut wtd).cast(),
        );
        let trust = classify_wintrust_status(code, false);
        let (publisher, signed_at) = if matches!(trust, TrustState::Unsigned) {
            (String::new(), String::new())
        } else {
            extract_signer_meta(wtd.hWVTStateData)
        };
        wtd.dwStateAction = WTD_STATEACTION_CLOSE;
        let _ = WinVerifyTrust(
            HWND(std::ptr::null_mut()),
            &raw mut action,
            (&raw mut wtd).cast(),
        );
        (trust, publisher, signed_at)
    }
}

fn verify_catalog(path: &str) -> Option<(TrustState, String, String)> {
    let file = File::open(path).ok()?;
    let hfile = HANDLE(file.as_raw_handle());
    let wide_member = to_wide_z(path);
    // SAFETY: Win32 Catalog admin + WinVerifyTrust catalog check released deterministically.
    unsafe {
        let mut h_admin = 0isize;
        let driver_guid = DRIVER_ACTION_VERIFY;
        if CryptCATAdminAcquireContext2(
            &raw mut h_admin,
            Some(&raw const driver_guid),
            PCWSTR::null(),
            None,
            Some(0),
        )
        .is_err()
        {
            return None;
        }
        let mut hash_len = 0u32;
        let _ =
            CryptCATAdminCalcHashFromFileHandle2(h_admin, hfile, &raw mut hash_len, None, Some(0));
        if hash_len == 0 || hash_len > 256 {
            let _ = CryptCATAdminReleaseContext(h_admin, 0);
            return None;
        }
        let mut hash = vec![0u8; hash_len as usize];
        if CryptCATAdminCalcHashFromFileHandle2(
            h_admin,
            hfile,
            &raw mut hash_len,
            Some(hash.as_mut_ptr()),
            Some(0),
        )
        .is_err()
        {
            let _ = CryptCATAdminReleaseContext(h_admin, 0);
            return None;
        }
        let h_cat = CryptCATAdminEnumCatalogFromHash(h_admin, &hash, Some(0), None);
        if h_cat == 0 {
            let _ = CryptCATAdminReleaseContext(h_admin, 0);
            return None;
        }
        let mut cat_info = CATALOG_INFO {
            cbStruct: size_of::<CATALOG_INFO>() as u32,
            ..Default::default()
        };
        let ok_info = CryptCATCatalogInfoFromContext(h_cat, &raw mut cat_info, 0).is_ok();
        let res = if ok_info {
            let tag_hex = hash.iter().map(|b| format!("{b:02X}")).collect::<String>();
            let wide_tag = to_wide_z(&tag_hex);
            let mut ci = WINTRUST_CATALOG_INFO {
                cbStruct: size_of::<WINTRUST_CATALOG_INFO>() as u32,
                pcwszCatalogFilePath: PCWSTR(cat_info.wszCatalogFile.as_ptr()),
                pcwszMemberTag: PCWSTR(wide_tag.as_ptr()),
                pcwszMemberFilePath: PCWSTR(wide_member.as_ptr()),
                hMemberFile: hfile,
                pbCalculatedFileHash: hash.as_mut_ptr(),
                cbCalculatedFileHash: hash_len,
                ..Default::default()
            };
            let mut wtd = WINTRUST_DATA {
                cbStruct: size_of::<WINTRUST_DATA>() as u32,
                dwUIChoice: WTD_UI_NONE,
                fdwRevocationChecks: WTD_REVOKE_NONE,
                dwUnionChoice: WTD_CHOICE_CATALOG,
                Anonymous: WINTRUST_DATA_0 {
                    pCatalog: &raw mut ci,
                },
                dwStateAction: WTD_STATEACTION_VERIFY,
                dwProvFlags: WTD_REVOCATION_CHECK_NONE | WTD_CACHE_ONLY_URL_RETRIEVAL,
                ..Default::default()
            };
            let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
            let code = WinVerifyTrust(
                HWND(std::ptr::null_mut()),
                &raw mut action,
                (&raw mut wtd).cast(),
            );
            let (publisher, signed_at) = extract_signer_meta(wtd.hWVTStateData);
            wtd.dwStateAction = WTD_STATEACTION_CLOSE;
            let _ = WinVerifyTrust(
                HWND(std::ptr::null_mut()),
                &raw mut action,
                (&raw mut wtd).cast(),
            );
            Some((classify_wintrust_status(code, true), publisher, signed_at))
        } else {
            None
        };
        let _ = CryptCATAdminReleaseCatalogContext(h_admin, h_cat, 0);
        let _ = CryptCATAdminReleaseContext(h_admin, 0);
        res
    }
}

unsafe fn extract_signer_meta(state_data: HANDLE) -> (String, String) {
    if state_data.is_invalid() || state_data.0.is_null() {
        return (String::new(), String::new());
    }
    let prov = WTHelperProvDataFromStateData(state_data);
    if prov.is_null() {
        return (String::new(), String::new());
    }
    let sgnr = WTHelperGetProvSignerFromChain(prov, 0, false, 0);
    if sgnr.is_null() {
        return (String::new(), String::new());
    }
    let signed_at = format_filetime((*sgnr).sftVerifyAsOf);
    let cert = WTHelperGetProvCertFromChain(sgnr, 0);
    if cert.is_null() || (*cert).pCert.is_null() {
        return (String::new(), signed_at);
    }
    let mut name = [0u16; 256];
    let n = CertGetNameStringW(
        (*cert).pCert,
        CERT_NAME_SIMPLE_DISPLAY_TYPE,
        0,
        None,
        Some(&mut name),
    );
    let pub_name = if n > 1 {
        String::from_utf16_lossy(&name[..(n as usize - 1)])
    } else {
        String::new()
    };
    (pub_name, signed_at)
}

fn format_filetime(ft: FILETIME) -> String {
    let v = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
    if v == 0 {
        return String::new();
    }
    crate::format::filetime(v)
}

pub(super) fn read_version_info(path: &str) -> (String, String, String) {
    let wide = to_wide_z(path);
    // SAFETY: Queries Windows Version resource strings into stack-local buffer.
    unsafe {
        let len = GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), None);
        if len == 0 || len > 1024 * 1024 {
            return Default::default();
        }
        let mut buf = vec![0u8; len as usize];
        if GetFileVersionInfoW(PCWSTR(wide.as_ptr()), None, len, buf.as_mut_ptr().cast()).is_err() {
            return Default::default();
        }
        let mut trans_ptr: *mut c_void = std::ptr::null_mut();
        let mut trans_len = 0u32;
        let q_trans = to_wide_z(r"\VarFileInfo\Translation");
        let (lang, cp) = if VerQueryValueW(
            buf.as_ptr().cast(),
            PCWSTR(q_trans.as_ptr()),
            &raw mut trans_ptr,
            &raw mut trans_len,
        )
        .as_bool()
            && trans_len >= 4
            && !trans_ptr.is_null()
        {
            let pair = std::slice::from_raw_parts(trans_ptr.cast::<u16>(), 2);
            (pair[0], pair[1])
        } else {
            (0x0409, 0x04B0)
        };
        let query = |field: &str| -> String {
            let sub = to_wide_z(&format!(r"\StringFileInfo\{lang:04X}{cp:04X}\{field}"));
            let mut val_ptr: *mut c_void = std::ptr::null_mut();
            let mut val_len = 0u32;
            if VerQueryValueW(
                buf.as_ptr().cast(),
                PCWSTR(sub.as_ptr()),
                &raw mut val_ptr,
                &raw mut val_len,
            )
            .as_bool()
                && val_len > 1
                && !val_ptr.is_null()
            {
                let sl = std::slice::from_raw_parts(val_ptr.cast::<u16>(), val_len as usize);
                let end = sl.iter().position(|&c| c == 0).unwrap_or(sl.len());
                String::from_utf16_lossy(&sl[..end]).trim().to_owned()
            } else {
                String::new()
            }
        };
        (
            query("CompanyName"),
            query("ProductName"),
            query("FileVersion"),
        )
    }
}
