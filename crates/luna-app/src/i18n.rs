//! UI language. Every label painted through `Painter::text` is looked up here, so most of
//! the UI translates without touching call sites; user content (file names, paths) is painted
//! with `text_raw`. Sentences with numbers are built by the helpers at the bottom.

use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    English,
    Vietnamese,
}

thread_local! {
    static LANG: Cell<Lang> = const { Cell::new(Lang::English) };
}

pub fn lang() -> Lang {
    LANG.with(Cell::get)
}

/// Switches the language and the painter's translation hook.
pub fn set_lang(l: Lang) {
    LANG.with(|c| c.set(l));
    let hook: Option<fn(&str) -> Option<String>> = match l {
        Lang::English => None,
        Lang::Vietnamese => Some(translate),
    };
    luna_ui::painter::set_translator(hook);
}

pub fn vi() -> bool {
    lang() == Lang::Vietnamese
}

/// The Windows display language: Vietnamese when the user's UI language is Vietnamese.
pub fn system_lang() -> Lang {
    // SAFETY: Returns the user's UI language id by value.
    let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    if id & 0x3FF == 0x2A {
        Lang::Vietnamese
    } else {
        Lang::English
    }
}

/// A fixed label (menus): its translation when one exists.
pub fn ts(s: &'static str) -> &'static str {
    if vi() {
        exact(s).unwrap_or(s)
    } else {
        s
    }
}

/// Label in the current language (unchanged when there is no translation).
#[cfg(test)]
pub fn t(s: &str) -> std::borrow::Cow<'_, str> {
    if !vi() {
        return std::borrow::Cow::Borrowed(s);
    }
    translate(s).map_or(std::borrow::Cow::Borrowed(s), std::borrow::Cow::Owned)
}

#[path = "i18n_table.rs"]
mod table;
use table::exact;

/// Drive kinds as `(English, Vietnamese)`; titles look like "Local Disk (D:)".
const DRIVES: [(&str, &str); 5] = [
    ("Local Disk", "Ổ đĩa cục bộ"),
    ("USB Drive", "Ổ USB"),
    ("Network Drive", "Ổ mạng"),
    ("DVD Drive", "Ổ DVD"),
    ("Drive", "Ổ đĩa"),
];

/// Prefix error labels as `(English, Vietnamese)`.
const ERRORS: [(&str, &str); 7] = [
    ("Invalid path: ", "Đường dẫn không hợp lệ: "),
    ("Not found: ", "Không tìm thấy: "),
    ("Not a folder: ", "Không phải thư mục: "),
    ("Access denied: ", "Không có quyền truy cập: "),
    ("Network sign-in failed: ", "Xác thực mạng thất bại: "),
    (
        "Network path unreachable: ",
        "Không thể kết nối đường dẫn mạng: ",
    ),
    (
        "WSL distribution is stopped or unavailable: ",
        "Bản phân phối WSL đang tắt hoặc chưa sẵn sàng: ",
    ),
];

/// Translates a dynamic string into an owned string under Vietnamese, leaving unknown names as-is.
pub(crate) fn tr_owned(s: &str) -> String {
    if vi() {
        translate(s).unwrap_or_else(|| s.to_owned())
    } else {
        s.to_owned()
    }
}

/// Vietnamese for `s`, including the patterns that carry numbers or names.
pub(crate) fn translate(s: &str) -> Option<String> {
    if let Some(v) = exact(s) {
        return Some(v.to_owned());
    }
    for (en, vi) in ERRORS {
        if let Some(rest) = s.strip_prefix(en) {
            return Some(format!("{vi}{rest}"));
        }
    }
    // Sorted column headers: "Name ↑".
    for arrow in [" \u{2191}", " \u{2193}"] {
        if let Some(head) = s.strip_suffix(arrow) {
            return exact(head).map(|v| format!("{v}{arrow}"));
        }
    }
    if let Some(n) = s.strip_suffix(" min ago") {
        return Some(format!("{n} phút trước"));
    }
    if let Some(n) = s.strip_suffix(" h ago") {
        return Some(format!("{n} giờ trước"));
    }
    if let Some((free, total)) = s.split_once(" free of ") {
        return Some(format!("Trống {free} / {total}"));
    }
    for (en, vi) in DRIVES {
        if let Some(rest) = s.strip_prefix(en) {
            if rest.is_empty() || rest.starts_with(" (") {
                return Some(format!("{vi}{rest}"));
            }
        }
    }
    if let Some(ext) = s.strip_suffix(" File") {
        if !ext.is_empty() && ext.len() <= 8 && !ext.contains(' ') {
            return Some(format!("Tệp {ext}"));
        }
    }
    None
}

#[path = "i18n_fmt.rs"]
mod fmt;
pub use fmt::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_labels_and_patterns() {
        assert_eq!(translate("Date modified").as_deref(), Some("Ngày sửa đổi"));
        assert_eq!(translate("Name \u{2191}").as_deref(), Some("Tên \u{2191}"));
        assert_eq!(translate("TXT File").as_deref(), Some("Tệp TXT"));
        assert_eq!(
            translate("Local Disk (D:)").as_deref(),
            Some("Ổ đĩa cục bộ (D:)")
        );
        assert_eq!(translate("5 min ago").as_deref(), Some("5 phút trước"));
        assert_eq!(
            translate("7.9 GB free of 200.1 GB").as_deref(),
            Some("Trống 7.9 GB / 200.1 GB")
        );
        assert_eq!(translate("Ctrl+C"), None, "keys stay as typed");
        assert_eq!(translate("My Long File"), None, "not a type label");
        assert_eq!(
            translate(r"Network path unreachable: \\srv\sh").as_deref(),
            Some(r"Không thể kết nối đường dẫn mạng: \\srv\sh")
        );
        assert_eq!(
            translate(r"WSL distribution is stopped or unavailable: \\wsl.localhost\Ubuntu")
                .as_deref(),
            Some(r"Bản phân phối WSL đang tắt hoặc chưa sẵn sàng: \\wsl.localhost\Ubuntu")
        );
        assert_eq!(
            translate("Network device").as_deref(),
            Some("Thiết bị mạng")
        );
        assert_eq!(translate("Recycle Bin").as_deref(), Some("Thùng rác"));
    }

    #[test]
    fn sentences_follow_the_language() {
        set_lang(Lang::English);
        assert_eq!(items(1), "1 item");
        assert_eq!(
            stats("1 KB", 2, 1),
            "1 KB \u{2022} 2 files \u{2022} 1 folder"
        );
        assert_eq!(t("Settings"), "Settings");
        set_lang(Lang::Vietnamese);
        assert_eq!(items(3), "3 mục");
        assert_eq!(t("Settings"), "Cài đặt");
        assert_eq!(
            confirm_delete_permanent(&["a.txt".into()]),
            "Xoá vĩnh viễn \u{201C}a.txt\u{201D}?"
        );
        assert_eq!(
            confirm_delete_permanent(&["a".into(), "b".into()]),
            "Xoá vĩnh viễn 2 mục?"
        );
        assert_eq!(
            confirm_recycle(&["a.txt".into()]),
            "Chuyển \u{201C}a.txt\u{201D} vào Thùng rác?"
        );
        assert_eq!(
            confirm_recycle(&["a".into(), "b".into()]),
            "Chuyển 2 mục vào Thùng rác?"
        );
        set_lang(Lang::English);
        assert_eq!(
            confirm_delete_permanent(&["a.txt".into()]),
            "Permanently delete \u{201C}a.txt\u{201D}?"
        );
        assert_eq!(
            confirm_recycle(&["a".into(), "b".into()]),
            "Move 2 items to the Recycle Bin?"
        );
    }
}
