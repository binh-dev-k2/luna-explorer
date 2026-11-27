use crate::error::AppError;
use crate::fs::list::to_wide_z;
use crate::shell::default_explorer::is_luna_command;
use serde::{Deserialize, Serialize};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE,
    REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE,
};

pub(crate) const BACKUP_VALUE_NAME: &str = "BackupJson";

pub(crate) struct RegKeyGuard(pub(crate) HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was opened or created by `RegOpenKeyExW`/`RegCreateKeyExW`.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub(crate) struct RegValueSnapshot {
    pub(crate) reg_type: u32,
    pub(crate) data: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RegTarget<'a> {
    pub(crate) class_subkey: &'a str,
    pub(crate) verb: &'a str,
    pub(crate) backup_name: &'a str,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
struct ClassBackup {
    existed: bool,
    default_val: Option<RegValueSnapshot>,
    delegate_val: Option<RegValueSnapshot>,
    #[serde(default)]
    shell_existed: bool,
    #[serde(default)]
    shell_default_val: Option<RegValueSnapshot>,
    #[serde(default = "default_true")]
    class_existed: bool,
}

fn default_true() -> bool {
    true
}

pub(crate) fn shell_subkey(base: &str, class_subkey: &str) -> String {
    format!(r"{base}\{class_subkey}\shell")
}

pub(crate) fn command_subkey_for(base: &str, class_subkey: &str, verb: &str) -> String {
    format!(r"{base}\{class_subkey}\shell\{verb}\command")
}

fn backup_subkey(backup_base: &str, backup_name: &str) -> String {
    format!(r"{backup_base}\{backup_name}")
}

fn try_delete_empty_parent_classes(classes_base: &str, class_subkey: &str) {
    if let Some((parent, _)) = class_subkey.rsplit_once('\\') {
        try_delete_empty_key_hkcu(&format!(r"{classes_base}\{class_subkey}"));
        try_delete_empty_key_hkcu(&format!(r"{classes_base}\{parent}"));
    }
}

pub(crate) fn decode_utf16_bytes(data: &[u8]) -> Option<String> {
    if data.len() < 2 {
        return Some(String::new());
    }
    let words: Vec<u16> = data
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let end = words.iter().position(|&c| c == 0).unwrap_or(words.len());
    Some(String::from_utf16_lossy(&words[..end]))
}

fn open_key_hkcu(subkey: &str, sam: REG_SAM_FLAGS) -> Option<RegKeyGuard> {
    let wide_sub = to_wide_z(subkey);
    let mut raw_key = HKEY::default();
    // SAFETY: Opens an existing `HKCU` subkey strictly under `HKEY_CURRENT_USER` with caller-requested SAM rights.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wide_sub.as_ptr()),
            Some(0),
            sam,
            &raw mut raw_key,
        )
    };
    (status == ERROR_SUCCESS).then_some(RegKeyGuard(raw_key))
}

pub(crate) fn open_key_read_hkcu(subkey: &str) -> Option<RegKeyGuard> {
    open_key_hkcu(subkey, KEY_READ)
}

pub(crate) fn open_key_write_hkcu(subkey: &str) -> Option<RegKeyGuard> {
    open_key_hkcu(subkey, KEY_READ | KEY_SET_VALUE)
}

pub(crate) fn key_exists_hkcu(subkey: &str) -> bool {
    open_key_read_hkcu(subkey).is_some()
}

pub(crate) fn create_key_write_hkcu(subkey: &str) -> Result<RegKeyGuard, AppError> {
    let wide_sub = to_wide_z(subkey);
    let mut raw_key = HKEY::default();
    // SAFETY: Creates or opens a subkey strictly under `HKEY_CURRENT_USER` (never `HKLM`).
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wide_sub.as_ptr()),
            Some(0),
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_READ | KEY_SET_VALUE,
            None,
            &raw mut raw_key,
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(AppError::from_win32_code(status.0, subkey));
    }
    Ok(RegKeyGuard(raw_key))
}

pub(crate) fn read_raw_value(hkey: HKEY, name: Option<&str>) -> Option<RegValueSnapshot> {
    let wide_name = name.map(to_wide_z);
    let name_ptr = wide_name
        .as_ref()
        .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    let mut byte_len = 0u32;
    let mut reg_type = REG_VALUE_TYPE(0);
    // SAFETY: Queries buffer size and type for an open `HKCU` registry handle.
    let size_status = unsafe {
        RegQueryValueExW(
            hkey,
            name_ptr,
            None,
            Some(&raw mut reg_type),
            None,
            Some(&raw mut byte_len),
        )
    };
    if size_status != ERROR_SUCCESS {
        return None;
    }
    let mut buf = vec![0u8; byte_len as usize];
    let mut actual = byte_len;
    let buf_ptr = (!buf.is_empty()).then_some(buf.as_mut_ptr());
    // SAFETY: `buf` holds at least `actual` writable bytes for `RegQueryValueExW`.
    let read_status = unsafe {
        RegQueryValueExW(
            hkey,
            name_ptr,
            None,
            Some(&raw mut reg_type),
            buf_ptr,
            Some(&raw mut actual),
        )
    };
    if read_status != ERROR_SUCCESS {
        return None;
    }
    buf.truncate(actual as usize);
    Some(RegValueSnapshot {
        reg_type: reg_type.0,
        data: buf,
    })
}

pub(crate) fn read_string_value_hkcu(subkey: &str, name: Option<&str>) -> Option<String> {
    let guard = open_key_read_hkcu(subkey)?;
    let snap = read_raw_value(guard.0, name)?;
    if snap.reg_type != REG_SZ.0 && snap.reg_type != REG_EXPAND_SZ.0 {
        return None;
    }
    decode_utf16_bytes(&snap.data)
}

pub(crate) fn write_raw_value(
    hkey: HKEY,
    name: Option<&str>,
    reg_type: u32,
    data: &[u8],
    path: &str,
) -> Result<(), AppError> {
    let wide_name = name.map(to_wide_z);
    let name_ptr = wide_name
        .as_ref()
        .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    let val_type = REG_VALUE_TYPE(reg_type);
    // SAFETY: `hkey` is an open writable `HKCU` handle and `data` is a valid byte slice of `val_type`.
    let status = unsafe { RegSetValueExW(hkey, name_ptr, Some(0), val_type, Some(data)) };
    if status != ERROR_SUCCESS {
        return Err(AppError::from_win32_code(status.0, path));
    }
    Ok(())
}

pub(crate) fn write_reg_sz(
    hkey: HKEY,
    name: Option<&str>,
    data: &str,
    path: &str,
) -> Result<(), AppError> {
    let wide_data = to_wide_z(data);
    let ptr = wide_data.as_ptr().cast::<u8>();
    let byte_len = wide_data.len() * 2;
    // SAFETY: `wide_data` is a contiguous NUL-terminated UTF-16 slice whose byte length is `byte_len`.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, byte_len) };
    write_raw_value(hkey, name, REG_SZ.0, bytes, path)
}

fn delete_value_hkcu(hkey: HKEY, name: Option<&str>, path: &str) -> Result<(), AppError> {
    let wide_name = name.map(to_wide_z);
    let name_ptr = wide_name
        .as_ref()
        .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    // SAFETY: Deletes only the named value on an open writable `HKCU` handle.
    let status = unsafe { RegDeleteValueW(hkey, name_ptr) };
    if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
        return Err(AppError::from_win32_code(status.0, path));
    }
    Ok(())
}

fn delete_subkey_tree_hkcu(subkey: &str) -> Result<(), AppError> {
    let wide_sub = to_wide_z(subkey);
    // SAFETY: Deletes only the specified `HKCU` subkey tree (never `HKLM`).
    let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide_sub.as_ptr())) };
    if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
        return Err(AppError::from_win32_code(status.0, subkey));
    }
    Ok(())
}

pub(crate) fn try_delete_empty_key_hkcu(subkey: &str) {
    let wide_sub = to_wide_z(subkey);
    // SAFETY: `RegDeleteKeyW` only removes an empty `HKCU` key and leaves non-empty siblings intact.
    let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(wide_sub.as_ptr())) };
}

pub(crate) fn remove_verb_tree(
    classes_base: &str,
    class_subkey: &str,
    verb: &str,
) -> Result<(), AppError> {
    delete_subkey_tree_hkcu(&command_subkey_for(classes_base, class_subkey, verb))?;
    try_delete_empty_key_hkcu(&format!(r"{classes_base}\{class_subkey}\shell\{verb}"));
    try_delete_empty_key_hkcu(&shell_subkey(classes_base, class_subkey));
    Ok(())
}

pub(crate) fn backup_target_if_needed(
    classes_base: &str,
    backup_base: &str,
    target: RegTarget<'_>,
) -> Result<(), AppError> {
    let bkey = backup_subkey(backup_base, target.backup_name);
    if read_string_value_hkcu(&bkey, Some(BACKUP_VALUE_NAME)).is_some() {
        return Ok(());
    }
    let cmd_key = command_subkey_for(classes_base, target.class_subkey, target.verb);
    let existed = key_exists_hkcu(&cmd_key);
    let (default_val, delegate_val) = match open_key_read_hkcu(&cmd_key) {
        Some(guard) => (
            read_raw_value(guard.0, None),
            read_raw_value(guard.0, Some("DelegateExecute")),
        ),
        None => (None, None),
    };
    if let Some(ref snap) = default_val {
        if decode_utf16_bytes(&snap.data).is_some_and(|s| is_luna_command(&s)) {
            return Ok(());
        }
    }
    let skey = shell_subkey(classes_base, target.class_subkey);
    let shell_existed = key_exists_hkcu(&skey);
    let shell_default_val = open_key_read_hkcu(&skey).and_then(|g| read_raw_value(g.0, None));
    let class_existed = key_exists_hkcu(&format!(r"{classes_base}\{}", target.class_subkey));
    let snapshot = ClassBackup {
        existed,
        default_val,
        delegate_val,
        shell_existed,
        shell_default_val,
        class_existed,
    };
    let json = serde_json::to_string(&snapshot).map_err(|e| AppError::Internal(e.to_string()))?;
    let guard = create_key_write_hkcu(&bkey)?;
    write_reg_sz(guard.0, Some(BACKUP_VALUE_NAME), &json, &bkey)
}

fn restore_optional_value(
    hkey: HKEY,
    name: Option<&str>,
    snap: Option<&RegValueSnapshot>,
    path: &str,
) -> Result<(), AppError> {
    match snap {
        Some(v) => write_raw_value(hkey, name, v.reg_type, &v.data, path),
        None => delete_value_hkcu(hkey, name, path),
    }
}

fn restore_shell_key(
    skey: &str,
    shell_existed: bool,
    shell_default_val: Option<&RegValueSnapshot>,
) -> Result<(), AppError> {
    if let Some(val) = shell_default_val {
        let guard = create_key_write_hkcu(skey)?;
        return write_raw_value(guard.0, None, val.reg_type, &val.data, skey);
    }
    if let Some(guard) = open_key_write_hkcu(skey) {
        delete_value_hkcu(guard.0, None, skey)?;
    }
    if !shell_existed {
        try_delete_empty_key_hkcu(skey);
    }
    Ok(())
}

pub(crate) fn restore_target_from_backup(
    classes_base: &str,
    backup_base: &str,
    target: RegTarget<'_>,
) -> Result<(), AppError> {
    let bkey = backup_subkey(backup_base, target.backup_name);
    let cmd_key = command_subkey_for(classes_base, target.class_subkey, target.verb);
    let skey = shell_subkey(classes_base, target.class_subkey);
    if let Some(json) = read_string_value_hkcu(&bkey, Some(BACKUP_VALUE_NAME)) {
        let backup: ClassBackup =
            serde_json::from_str(&json).map_err(|e| AppError::Internal(e.to_string()))?;
        if backup.existed {
            let guard = create_key_write_hkcu(&cmd_key)?;
            restore_optional_value(guard.0, None, backup.default_val.as_ref(), &cmd_key)?;
            restore_optional_value(
                guard.0,
                Some("DelegateExecute"),
                backup.delegate_val.as_ref(),
                &cmd_key,
            )?;
        } else {
            remove_verb_tree(classes_base, target.class_subkey, target.verb)?;
        }
        restore_shell_key(
            &skey,
            backup.shell_existed,
            backup.shell_default_val.as_ref(),
        )?;
        if !backup.class_existed {
            try_delete_empty_parent_classes(classes_base, target.class_subkey);
        }
        delete_subkey_tree_hkcu(&bkey)?;
        try_delete_empty_key_hkcu(backup_base);
        if let Some((parent, _)) = backup_base.rsplit_once('\\') {
            try_delete_empty_key_hkcu(parent);
        }
        return Ok(());
    }
    if read_string_value_hkcu(&cmd_key, None).is_some_and(|val| is_luna_command(&val)) {
        remove_verb_tree(classes_base, target.class_subkey, target.verb)?;
        if read_string_value_hkcu(&skey, None)
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("open"))
        {
            if let Some(guard) = open_key_write_hkcu(&skey) {
                delete_value_hkcu(guard.0, None, &skey)?;
            }
            try_delete_empty_key_hkcu(&skey);
        }
        try_delete_empty_parent_classes(classes_base, target.class_subkey);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) struct HkcuTestTreeGuard(pub(crate) String);

#[cfg(test)]
impl Drop for HkcuTestTreeGuard {
    fn drop(&mut self) {
        let _ = delete_subkey_tree_hkcu(&self.0);
    }
}
