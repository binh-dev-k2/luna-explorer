//! Numbered and parameterized UI sentences formatted for the active language.

fn pick(en: String, vi: String) -> String {
    if super::vi() {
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
    match (kind, super::vi()) {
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
        ("new file", false) => "new file",
        ("new file", true) => "tạo tệp",
        ("new folder with selection", false) => "new folder with selection",
        ("new folder with selection", true) => "gom vào thư mục",
        ("compress", false) => "compress",
        ("compress", true) => "nén ZIP",
        ("extract", false) => "extract",
        ("extract", true) => "giải nén",
        ("create", false) => "create",
        ("create", true) => "tạo mới",
        _ => "",
    }
}

fn op_line(en: &str, vi: &str, kind: &str, n: usize) -> String {
    let what = op_name(kind);
    match (super::vi(), n) {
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

pub fn cannot_undo_changed(name: &str) -> String {
    pick(
        format!("Cannot undo because \u{201C}{name}\u{201D} changed"),
        format!("Không thể hoàn tác vì \u{201C}{name}\u{201D} đã thay đổi"),
    )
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

pub fn missing_helpers_msg(names: &str) -> String {
    pick(
        format!("Missing in install folder: {names}"),
        format!("Thiếu trong thư mục cài đặt: {names}"),
    )
}

pub fn helpers_repaired(names: &str) -> String {
    pick(
        format!("Installed helper files: {names}"),
        format!("Đã bổ sung tệp hỗ trợ: {names}"),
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

pub fn confirm_recycle(names: &[String]) -> String {
    match names {
        [one] => pick(
            format!("Move \u{201C}{one}\u{201D} to the Recycle Bin?"),
            format!("Chuyển \u{201C}{one}\u{201D} vào Thùng rác?"),
        ),
        many => pick(
            format!("Move {} items to the Recycle Bin?", many.len()),
            format!("Chuyển {} mục vào Thùng rác?", many.len()),
        ),
    }
}

/// "1.2 MB • 3 files • 1 folder".
pub fn stats(size: &str, files: usize, folders: usize) -> String {
    let dot = " \u{2022} ";
    if super::vi() {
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
