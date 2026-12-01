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
const ERRORS: [(&str, &str); 6] = [
    ("Invalid path: ", "Đường dẫn không hợp lệ: "),
    ("Not found: ", "Không tìm thấy: "),
    ("Not a folder: ", "Không phải thư mục: "),
    ("Access denied: ", "Không có quyền truy cập: "),
    ("Network sign-in failed: ", "Xác thực mạng thất bại: "),
    (
        "Network path unreachable: ",
        "Không thể kết nối đường dẫn mạng: ",
    ),
];

/// Vietnamese for `s`, including the patterns that carry numbers or names.
fn translate(s: &str) -> Option<String> {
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

// --- Sentences with numbers ---------------------------------------------------------------

fn pick(en: String, vi: String) -> String {
    if self::vi() {
        vi
    } else {
        en
    }
}

pub fn items(n: usize) -> String {
    let en = if n == 1 {
        "1 item".to_owned()
    } else {
        format!("{n} items")
    };
    pick(en, format!("{n} mục"))
}

pub fn selected(k: usize, n: usize) -> String {
    pick(format!("{k} of {n} selected"), format!("Đã chọn {k} / {n}"))
}

pub fn matching(n: usize, total: usize) -> String {
    pick(
        format!("{n} of {total} items match"),
        format!("{n} / {total} mục khớp"),
    )
}

pub fn loading(n: usize) -> String {
    pick(
        format!("Loading\u{2026} {n}"),
        format!("Đang tải\u{2026} {n}"),
    )
}

pub fn drives(n: usize) -> String {
    pick(format!("{n} drives"), format!("{n} ổ đĩa"))
}

pub fn searching(q: &str, n: usize) -> String {
    pick(
        format!("Searching subfolders for \u{201C}{q}\u{201D}\u{2026} {n} found"),
        format!("Đang tìm \u{201C}{q}\u{201D} trong thư mục con\u{2026} thấy {n}"),
    )
}

pub fn first_results(n: usize) -> String {
    pick(
        format!("First {n} results \u{2014} refine the search"),
        format!("{n} kết quả đầu tiên \u{2014} hãy thu hẹp từ khoá"),
    )
}

pub fn results(n: usize) -> String {
    pick(
        format!("{n} results in subfolders \u{2022} Esc to go back"),
        format!("{n} kết quả trong thư mục con \u{2022} Esc để quay lại"),
    )
}

pub fn no_match(q: &str) -> String {
    pick(
        format!("No items match \u{201C}{q}\u{201D}"),
        format!("Không có mục nào khớp \u{201C}{q}\u{201D}"),
    )
}

pub fn cant_find(q: &str) -> String {
    pick(
        format!("Can't find \u{201C}{q}\u{201D}"),
        format!("Không tìm thấy \u{201C}{q}\u{201D}"),
    )
}

pub fn contains(files: u64, folders: u64) -> String {
    let en = |n: u64, one: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {one}s")
        }
    };
    pick(
        format!("{}, {}", en(files, "file"), en(folders, "folder")),
        format!("{files} tệp, {folders} thư mục"),
    )
}

pub fn counting() -> String {
    pick(
        "Calculating\u{2026}".to_owned(),
        "Đang tính\u{2026}".to_owned(),
    )
}

fn op_name(kind: &str) -> &'static str {
    match (kind, self::vi()) {
        ("rename", false) => "rename",
        ("rename", true) => "đổi tên",
        ("move", false) => "move",
        ("move", true) => "di chuyển",
        ("copy", false) => "copy",
        ("copy", true) => "sao chép",
        ("delete", false) => "delete",
        ("delete", true) => "xoá",
        ("new folder", false) => "new folder",
        ("new folder", true) => "tạo thư mục",
        _ => "",
    }
}

fn op_line(en: &str, vi: &str, kind: &str, n: usize) -> String {
    let what = op_name(kind);
    match (self::vi(), n) {
        (false, 0 | 1) => format!("{en} {what}"),
        (false, _) => format!("{en} {what} ({n} items)"),
        (true, 0 | 1) => format!("{vi}: {what}"),
        (true, _) => format!("{vi}: {what} ({n} mục)"),
    }
}

pub fn undid(kind: &str, n: usize) -> String {
    op_line("Undid", "Đã hoàn tác", kind, n)
}

pub fn redid(kind: &str, n: usize) -> String {
    op_line("Redid", "Đã làm lại", kind, n)
}

pub fn installed_to(dir: &str) -> String {
    pick(
        format!("Installed to {dir} \u{2022} open Luna from the Start menu"),
        format!("Đã cài vào {dir} \u{2022} mở Luna từ menu Start"),
    )
}

pub fn update_available(v: &str) -> String {
    pick(
        format!("Luna {v} is available \u{2022} Settings \u{203A} Updates to install"),
        format!("Đã có Luna {v} \u{2022} Cài đặt \u{203A} Cập nhật để cài"),
    )
}

pub fn updated_to(v: &str) -> String {
    pick(
        format!("Updated to {v} \u{2022} restart Luna to use it"),
        format!("Đã cập nhật lên {v} \u{2022} khởi động lại Luna để dùng"),
    )
}

pub fn update_failed(e: &str) -> String {
    pick(
        format!("Couldn't update: {e}"),
        format!("Không cập nhật được: {e}"),
    )
}

pub fn pinned_n(n: usize) -> String {
    pick(
        format!("Pinned {n} folders to the sidebar"),
        format!("Đã ghim {n} thư mục vào thanh bên"),
    )
}

pub fn confirm_delete_permanent(names: &[String]) -> String {
    match names {
        [one] => pick(
            format!("Permanently delete \u{201C}{one}\u{201D}?"),
            format!("Xoá vĩnh viễn \u{201C}{one}\u{201D}?"),
        ),
        many => pick(
            format!("Permanently delete {} items?", many.len()),
            format!("Xoá vĩnh viễn {} mục?", many.len()),
        ),
    }
}

/// "1.2 MB • 3 files • 1 folder".
pub fn stats(size: &str, files: usize, folders: usize) -> String {
    let dot = " \u{2022} ";
    if self::vi() {
        return format!("{size}{dot}{files} tệp{dot}{folders} thư mục");
    }
    let plural = |n: usize, one: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {one}s")
        }
    };
    format!(
        "{size}{dot}{}{dot}{}",
        plural(files, "file"),
        plural(folders, "folder")
    )
}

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
        set_lang(Lang::English);
        assert_eq!(
            confirm_delete_permanent(&["a.txt".into()]),
            "Permanently delete \u{201C}a.txt\u{201D}?"
        );
    }
}
