//! Minimal HKEY_CURRENT_USER helpers (Luna never writes outside HKCU).

use crate::path::to_wide_z;
use crate::CoreError;
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegGetValueW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
};

fn err(code: u32, what: &str) -> CoreError {
    CoreError::Win32 {
        code,
        path: format!(r"HKCU\{what}"),
    }
}

enum Data<'a> {
    Str(&'a str),
    Dword(u32),
}

fn set(key: &str, name: Option<&str>, data: Data) -> Result<(), CoreError> {
    let wkey = to_wide_z(key);
    let mut h = HKEY::default();
    // SAFETY: Creates/opens a key under HKCU; `h` is closed below.
    let r = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wkey.as_ptr()),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &raw mut h,
            None,
        )
    };
    if r.is_err() {
        return Err(err(r.0, key));
    }
    let wname = name.map(to_wide_z);
    let name_ptr = wname
        .as_ref()
        .map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
    let r = match data {
        Data::Str(s) => {
            let w = to_wide_z(s);
            // SAFETY: REG_SZ bytes of a NUL-terminated UTF-16 string.
            let bytes = unsafe { std::slice::from_raw_parts(w.as_ptr().cast::<u8>(), w.len() * 2) };
            // SAFETY: Writing to the key opened above.
            unsafe { RegSetValueExW(h, name_ptr, None, REG_SZ, Some(bytes)) }
        }
        Data::Dword(v) => {
            let bytes = v.to_le_bytes();
            // SAFETY: Writing a DWORD to the key opened above.
            unsafe { RegSetValueExW(h, name_ptr, None, REG_DWORD, Some(&bytes)) }
        }
    };
    // SAFETY: Closing the key opened above.
    let _ = unsafe { RegCloseKey(h) };
    if r.is_err() {
        return Err(err(r.0, key));
    }
    Ok(())
}

/// Sets a string value (`None` = the key's default value), creating the key.
pub fn set_str(key: &str, name: Option<&str>, value: &str) -> Result<(), CoreError> {
    set(key, name, Data::Str(value))
}

pub fn set_dword(key: &str, name: &str, value: u32) -> Result<(), CoreError> {
    set(key, Some(name), Data::Dword(value))
}

/// Reads a string value; `None` when the key or value is missing.
pub fn get_str(key: &str, name: Option<&str>) -> Option<String> {
    let wkey = to_wide_z(key);
    let wname = name.map(to_wide_z);
    let name_ptr = wname
        .as_ref()
        .map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: Reads into a local buffer of the declared byte size.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(wkey.as_ptr()),
            name_ptr,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if r.is_err() {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
}

/// Deletes a key and everything below it (missing keys are fine).
pub fn delete_tree(key: &str) -> Result<(), CoreError> {
    let wkey = to_wide_z(key);
    // SAFETY: Deleting a subtree of HKCU named by a NUL-terminated string.
    let r = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wkey.as_ptr())) };
    if r.is_err() && r != ERROR_FILE_NOT_FOUND {
        return Err(err(r.0, key));
    }
    Ok(())
}

/// Deletes one value of an existing key (missing is fine). `None` = the default value.
pub fn delete_value(key: &str, name: Option<&str>) -> Result<(), CoreError> {
    let wkey = to_wide_z(key);
    let mut h = HKEY::default();
    // SAFETY: Opens the key for writing; closed below.
    let r = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wkey.as_ptr()),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &raw mut h,
            None,
        )
    };
    if r.is_err() {
        return Err(err(r.0, key));
    }
    let wname = name.map(to_wide_z);
    let name_ptr = wname
        .as_ref()
        .map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
    // SAFETY: Deleting a value of the key opened above.
    let r = unsafe { RegDeleteValueW(h, name_ptr) };
    // SAFETY: Closing the key opened above.
    let _ = unsafe { RegCloseKey(h) };
    if r.is_err() && r != ERROR_FILE_NOT_FOUND {
        return Err(err(r.0, key));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn prune_empty_test_root() {
    use windows::Win32::System::Registry::RegDeleteKeyW;
    let wkey = to_wide_z(r"Software\LunaTest");
    // SAFETY: `RegDeleteKeyW` succeeds only if `HKCU\Software\LunaTest` has no remaining subkeys.
    let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(wkey.as_ptr())) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_reads_and_deletes_under_a_test_key() {
        let base = r"Software\LunaTest\winreg";
        delete_tree(base).unwrap();
        set_str(&format!(r"{base}\a"), None, "default").unwrap();
        set_str(&format!(r"{base}\a"), Some("name"), "Lúna").unwrap();
        set_dword(&format!(r"{base}\a"), "n", 7).unwrap();
        assert_eq!(
            get_str(&format!(r"{base}\a"), None).as_deref(),
            Some("default")
        );
        assert_eq!(
            get_str(&format!(r"{base}\a"), Some("name")).as_deref(),
            Some("Lúna")
        );
        delete_value(&format!(r"{base}\a"), Some("name")).unwrap();
        assert_eq!(get_str(&format!(r"{base}\a"), Some("name")), None);
        delete_tree(base).unwrap();
        assert_eq!(get_str(&format!(r"{base}\a"), None), None);
        delete_tree(base).unwrap(); // deleting a missing key is fine
        prune_empty_test_root();
    }
}
