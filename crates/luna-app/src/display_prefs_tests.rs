use super::super::*;
use super::system_client_area_animation;

#[test]
fn round_trips_all_settings_and_defaults() {
    let mut d = Display {
        startup_mode: StartupMode::RestoreTabs,
        per_folder_sort: true,
        per_folder_view: true,
        hidden: true,
        extensions: false,
        thumbnails: false,
        confirm_recycle: true,
        theme: Mode::Dark,
        density: Density::Spacious,
        visual_effects: false,
        smooth_scroll: false,
        reduce_motion: true,
        view: View::Columns,
        lang: Lang::Vietnamese,
        sidebar_collapsed: true,
        sidebar_sections_collapsed: 5,
        thumb_size: 200,
        show_home_recent: false,
        show_sidebar_tags: false,
        dir_sizes: false,
        thumb_disk_cache: false,
        thumb_cache_limit_mb: 2048,
        cloud_status: false,
        git_status: false,
        split_ratio_pct: 62,
        toolbar_bottom: true,
        sidebar_order: [
            SidebarSectionId::Drives,
            SidebarSectionId::Pinned,
            SidebarSectionId::Linux,
            SidebarSectionId::Tags,
            SidebarSectionId::Network,
            SidebarSectionId::RecycleBin,
        ],
        sidebar_hidden_mask: 1 << (SidebarSectionId::Tags as u8),
        intercept_show_in_folder: true,
        browse_zip: false,
        shell_extensions: false,
        menu_quick_actions: false,
        pdf_internet_thumbs: true,
        quick_preview_space: false,
        auto_preview_pane: true,
        office_preview_handler: false,
        preview_text_size: TextSize::Large,
        preview_pretty: false,
        preview_markdown: false,
        preview_mute_video: false,
        search_index: true,
        index_system_folders: true,
        index_paused: true,
        remember_history: false,
        launcher_global_hotkey: false,
        default_fm: false,
        installed: false,
        autostart: false,
        wsl_available: false,
    };
    let mut s = Settings::default();
    d.store(&mut s);
    let loaded = Display::load(&s);
    assert_eq!(loaded, d);
    d = Display::default();
    let fresh = Display::load(&Settings::default());
    assert_eq!(
        fresh.reduce_motion,
        !system_client_area_animation(),
        "reduce_motion follows Windows SPI_GETCLIENTAREAANIMATION when unset"
    );
    assert_eq!(
        Display {
            lang: Lang::English,
            reduce_motion: false,
            ..fresh
        },
        d
    );
}

#[test]
fn reads_legacy_index_system_cache_key_inverted() {
    let mut s = Settings::default();
    s.set("index_system_cache", "1");
    assert!(!Display::load(&s).index_system_folders);

    s.set("index_system_cache", "0");
    assert!(Display::load(&s).index_system_folders);

    // Explicit new key takes precedence over legacy key.
    s.set("index_system_folders", "0");
    assert!(!Display::load(&s).index_system_folders);
}

#[test]
fn hides_extensions_only_for_files() {
    set(Display {
        extensions: false,
        ..Display::default()
    });
    assert_eq!(shown_name("report.final.txt", false), "report.final");
    assert_eq!(shown_name(".gitignore", false), ".gitignore");
    assert_eq!(shown_name("my.folder", true), "my.folder");
    set(Display::default());
    assert_eq!(shown_name("a.txt", false), "a.txt");
}

#[test]
fn delete_confirm_respects_flag_and_shift() {
    assert_eq!(delete_confirm_kind(false, false), DeleteConfirm::None);
    assert_eq!(delete_confirm_kind(true, false), DeleteConfirm::Recycle);
    assert_eq!(delete_confirm_kind(false, true), DeleteConfirm::Permanent);
    assert_eq!(delete_confirm_kind(true, true), DeleteConfirm::Permanent);
}
