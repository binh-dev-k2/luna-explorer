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

fn exact(s: &str) -> Option<&'static str> {
    Some(match s {
        // Places and chrome
        "Home" => "Trang chủ",
        "Quick access" => "Truy cập nhanh",
        "This PC" => "Máy tính này",
        "Desktop" => "Màn hình nền",
        "Downloads" => "Tải xuống",
        "Documents" => "Tài liệu",
        "Pictures" => "Ảnh",
        "Music" => "Nhạc",
        "Videos" => "Video",
        "Search this folder" => "Tìm trong thư mục này",
        "Sort by" => "Sắp xếp theo",
        "Select a file to preview" => "Chọn một tệp để xem trước",
        "This folder is empty" => "Thư mục này trống",
        "Loading\u{2026}" => "Đang tải\u{2026}",
        "Searching\u{2026}" => "Đang tìm\u{2026}",
        "Nothing found in this folder or its subfolders" => {
            "Không tìm thấy gì trong thư mục này và các thư mục con"
        }
        "Open a different folder in the other pane" => "Mở một thư mục khác ở khung bên kia",
        "Good morning" => "Chào buổi sáng",
        "Good afternoon" => "Chào buổi chiều",
        "Good evening" => "Chào buổi tối",
        "Pinned" => "Đã ghim",
        "Drives" => "Ổ đĩa",
        "Recent files" => "Tệp gần đây",
        "Just now" => "Vừa xong",
        "Yesterday" => "Hôm qua",
        // Columns and details
        "Name" => "Tên",
        "Date modified" => "Ngày sửa đổi",
        "Date created" => "Ngày tạo",
        "Type" => "Loại",
        "Size" => "Kích thước",
        "Attributes" => "Thuộc tính",
        "Modified" => "Sửa đổi",
        "Contains" => "Gồm",
        "File folder" => "Thư mục tệp",
        "File" => "Tệp",
        "Reset columns" => "Đặt lại cột",
        // Settings
        "Settings" => "Cài đặt",
        "Theme" => "Giao diện",
        "System follows the Windows setting" => "Hệ thống: theo cài đặt của Windows",
        "System" => "Hệ thống",
        "Light" => "Sáng",
        "Dark" => "Tối",
        "Default view" => "Kiểu xem mặc định",
        "Used for new tabs and windows" => "Dùng cho tab và cửa sổ mới",
        "Details" => "Chi tiết",
        "Grid" => "Lưới",
        "Hidden files" => "Tệp ẩn",
        "Also Ctrl+H" => "Hoặc Ctrl+H",
        "Hide" => "Ẩn",
        "Show" => "Hiện",
        "File extensions" => "Phần mở rộng",
        "Show .txt, .jpg\u{2026} after names" => "Hiện .txt, .jpg\u{2026} sau tên tệp",
        "Thumbnails" => "Ảnh thu nhỏ",
        "Photo and video previews in grid view" => "Xem trước ảnh và video ở kiểu lưới",
        "On" => "Bật",
        "Off" => "Tắt",
        "Columns" => "Cột",
        "Right-click the column header to pick columns" => "Chuột phải vào tiêu đề cột để chọn",
        "Reset" => "Đặt lại",
        "Saved automatically" => "Tự động lưu",
        "Language" => "Ngôn ngữ",
        "Menus, labels and messages" => "Menu, nhãn và thông báo",
        // Shortcut reference
        "Keyboard shortcuts" => "Phím tắt",
        "Press Esc or F1 to close" => "Nhấn Esc hoặc F1 để đóng",
        "Navigation" => "Di chuyển",
        "Selection" => "Chọn",
        "Files" => "Tệp",
        "Tabs" => "Tab",
        "Split view" => "Chia đôi",
        "View & search" => "Xem và tìm kiếm",
        "Back" => "Quay lại",
        "Forward" => "Tiến tới",
        "Up one level" => "Lên một cấp",
        "Open selected item" => "Mở mục đã chọn",
        "Refresh" => "Làm mới",
        "Rename" => "Đổi tên",
        "Back / Forward" => "Quay lại / Tiến tới",
        "Mouse back / forward" => "Nút chuột lùi / tiến",
        "Arrow keys" => "Phím mũi tên",
        "Shift+Arrows" => "Shift+Mũi tên",
        "Move selection" => "Di chuyển vùng chọn",
        "Extend selection" => "Mở rộng vùng chọn",
        "First / last item" => "Mục đầu / cuối",
        "Select all" => "Chọn tất cả",
        "Toggle item" => "Chọn hoặc bỏ chọn",
        "Select range" => "Chọn một dãy",
        "Type a name" => "Gõ tên",
        "Jump to item" => "Nhảy tới mục",
        "Copy / Cut" => "Sao chép / Cắt",
        "Paste" => "Dán",
        "Move to Recycle Bin" => "Chuyển vào Thùng rác",
        "Delete permanently" => "Xoá vĩnh viễn",
        "New folder" => "Thư mục mới",
        "Copy path" => "Sao chép đường dẫn",
        "Context menu" => "Menu chuột phải",
        "Properties" => "Thuộc tính",
        "Open in Terminal" => "Mở trong Terminal",
        "Copy name" => "Sao chép tên",
        "New tab" => "Tab mới",
        "Close tab" => "Đóng tab",
        "Reopen closed tab" => "Mở lại tab vừa đóng",
        "Next tab" => "Tab tiếp theo",
        "Previous tab" => "Tab trước",
        "Go to tab" => "Tới tab",
        "Middle-click folder" => "Chuột giữa thư mục",
        "Open in new tab" => "Mở trong tab mới",
        "Switch pane" => "Đổi khung",
        "Copy to other pane" => "Sao chép sang khung kia",
        "Move to other pane" => "Chuyển sang khung kia",
        "Type a path" => "Gõ đường dẫn",
        "Tab (address bar)" => "Tab (thanh địa chỉ)",
        "Complete folder name" => "Hoàn thành tên thư mục",
        "Enter (search box)" => "Enter (ô tìm)",
        "Search subfolders" => "Tìm trong thư mục con",
        "Clear search / close" => "Xoá tìm kiếm / đóng",
        "Preview pane" => "Khung xem trước",
        "Details view" => "Kiểu chi tiết",
        "Grid view" => "Kiểu lưới",
        "Show hidden files" => "Hiện tệp ẩn",
        "Ctrl+N / drag tab out" => "Ctrl+N / kéo tab ra",
        "New window" => "Cửa sổ mới",
        // Menus and messages
        "Pin to sidebar" => "Ghim vào thanh bên",
        "Unpin from sidebar" => "Bỏ ghim khỏi thanh bên",
        "Move up" => "Đưa lên",
        "Move down" => "Đưa xuống",
        "Opened in new tab" => "Đã mở trong tab mới",
        "Showing hidden files" => "Đang hiện tệp ẩn",
        "Hiding hidden files" => "Đã ẩn tệp ẩn",
        "Pinned to the sidebar" => "Đã ghim vào thanh bên",
        "Only folders can be pinned" => "Chỉ ghim được thư mục",
        "Open its folder to rename this item" => "Mở thư mục chứa mục này để đổi tên",
        "Copied" => "Đã sao chép",
        "Path copied" => "Đã sao chép đường dẫn",
        "Cancelled" => "Đã huỷ",
        _ => return None,
    })
}

/// Drive kinds as `(English, Vietnamese)`; titles look like "Local Disk (D:)".
const DRIVES: [(&str, &str); 5] = [
    ("Local Disk", "Ổ đĩa cục bộ"),
    ("USB Drive", "Ổ USB"),
    ("Network Drive", "Ổ mạng"),
    ("DVD Drive", "Ổ DVD"),
    ("Drive", "Ổ đĩa"),
];

/// Vietnamese for `s`, including the patterns that carry numbers or names.
fn translate(s: &str) -> Option<String> {
    if let Some(v) = exact(s) {
        return Some(v.to_owned());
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

pub fn pinned_n(n: usize) -> String {
    pick(
        format!("Pinned {n} folders to the sidebar"),
        format!("Đã ghim {n} thư mục vào thanh bên"),
    )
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
        set_lang(Lang::English);
    }
}
