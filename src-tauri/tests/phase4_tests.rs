use luna_explorer_lib::shell::clipboard::{
    clear_clipboard_sync, read_clipboard_text_sync, write_clipboard_text_sync,
};
use luna_explorer_lib::shell::context_menu::query_context_menu_count_sync;
use luna_explorer_lib::shell::open::escape_ps_single_quoted;
use std::fs;
use tempfile::tempdir;

#[test]
fn clipboard_text_roundtrip_writes_and_reads_unicode() {
    let sample = "D:\\Tài liệu\\Báo cáo '2026'\\test.txt";
    write_clipboard_text_sync(sample).expect("write unicode text to clipboard");
    let got = read_clipboard_text_sync().expect("read unicode text from clipboard");
    assert_eq!(got, sample);
    clear_clipboard_sync().expect("clear clipboard");
}

#[test]
fn shell_context_menu_queries_items_for_file_and_folder_background() {
    let dir = tempdir().expect("tempdir");
    let file_path = dir.path().join("sample.txt");
    fs::write(&file_path, b"luna context menu test").expect("write temp file");
    let dir_str = dir.path().to_string_lossy().to_string();

    let file_count = query_context_menu_count_sync(&dir_str, &["sample.txt".to_owned()])
        .expect("query file context menu items");
    assert!(
        file_count > 0,
        "expected native Windows shell menu items for file, got {file_count}"
    );

    let bg_count =
        query_context_menu_count_sync(&dir_str, &[]).expect("query background context menu items");
    assert!(
        bg_count > 0,
        "expected native Windows shell menu items for folder background, got {bg_count}"
    );
}

#[test]
fn escape_ps_single_quoted_handles_apostrophes() {
    assert_eq!(
        escape_ps_single_quoted("C:\\Users\\O'Connor\\My 'Docs'"),
        "C:\\Users\\O''Connor\\My ''Docs''"
    );
}
