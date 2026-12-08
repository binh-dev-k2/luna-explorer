//! Settings tabs, interaction choices, and active-state lookup.

use crate::display::{Density, Display, SidebarSectionId, StartupMode, TextSize};
use crate::i18n::Lang;
use crate::layout::View;
use luna_ui::palette::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Appearance,
    Files,
    Preview,
    System,
    Launcher,
    Benchmark,
    App,
}

pub const TABS: [SettingsTab; 7] = [
    SettingsTab::Appearance,
    SettingsTab::Files,
    SettingsTab::Preview,
    SettingsTab::System,
    SettingsTab::Launcher,
    SettingsTab::Benchmark,
    SettingsTab::App,
];

impl SettingsTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Files => "Files & View",
            Self::Preview => "Preview",
            Self::System => "Search & System",
            Self::Launcher => "Launcher",
            Self::Benchmark => "Benchmark",
            Self::App => "About & Updates",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::Appearance => "\u{E790}",
            Self::Files => "\u{F12B}",
            Self::Preview => "\u{E8A1}",
            Self::System => "\u{E713}",
            Self::Launcher => "\u{E721}",
            Self::Benchmark => "\u{E9D9}",
            Self::App => "\u{E946}",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Tab(SettingsTab),
    StartupMode(StartupMode),
    PerFolderSort(bool),
    PerFolderView(bool),
    Theme(Mode),
    Density(Density),
    VisualEffects(bool),
    SmoothScroll(bool),
    ReduceMotion(bool),
    ShowHomeRecent(bool),
    ShowSidebarTags(bool),
    DirSizes(bool),
    ClearDirSizes,
    View(View),
    Hidden(bool),
    Extensions(bool),
    Thumbnails(bool),
    ThumbDiskCache(bool),
    ThumbCacheLimit(u16),
    ClearThumbCache,
    CloudStatus(bool),
    ToolbarBottom(bool),
    SidebarToggle(SidebarSectionId),
    SidebarMoveUp(SidebarSectionId),
    DefaultFm(bool),
    InterceptShowInFolder(bool),
    RestoreExplorer,
    BrowseZip(bool),
    ShellExtensions(bool),
    MenuQuickActions(bool),
    PdfInternetThumbs(bool),
    QuickPreviewSpace(bool),
    AutoPreviewPane(bool),
    OfficePreviewHandler(bool),
    PreviewTextSize(TextSize),
    PreviewPretty(bool),
    PreviewMarkdown(bool),
    PreviewMuteVideo(bool),
    ConfirmRecycle(bool),
    Language(Lang),
    SearchIndex(bool),
    IndexSystemFolders(bool),
    IndexPaused(bool),
    ExcludeFolder,
    ReincludeFolder(usize),
    ResetExcludesRebuild,
    RebuildIndex,
    ClearIndexOff,
    RememberHistory(bool),
    ClearTypedHistory,
    ClearSearchHistory,
    Autostart(bool),
    LauncherGlobal(bool),
    RecordHotkey,
    ResetHotkey,
    GitStatus(bool),
    ClearGitTrust,
    UnhideLauncherItem(usize),
    ClearLauncherHidden,
    ClearAdminLog,
    Install,
    Updates,
    ResetColumns,
    RunBenchmark,
    StopBenchmark,
    Close,
}

pub fn selected(c: Choice, d: &Display) -> bool {
    match c {
        Choice::StartupMode(m) => d.startup_mode == m,
        Choice::PerFolderSort(b) => d.per_folder_sort == b,
        Choice::PerFolderView(b) => d.per_folder_view == b,
        Choice::Theme(m) => d.theme == m,
        Choice::Density(den) => d.density == den,
        Choice::VisualEffects(b) => d.visual_effects == b,
        Choice::SmoothScroll(b) => d.smooth_scroll == b,
        Choice::ReduceMotion(b) => d.reduce_motion == b,
        Choice::ShowHomeRecent(b) => d.show_home_recent == b,
        Choice::ShowSidebarTags(b) => d.show_sidebar_tags == b,
        Choice::DirSizes(b) => d.dir_sizes == b,
        Choice::View(v) => d.view == v,
        Choice::Hidden(b) => d.hidden == b,
        Choice::Extensions(b) => d.extensions == b,
        Choice::Thumbnails(b) => d.thumbnails == b,
        Choice::ThumbDiskCache(b) => d.thumb_disk_cache == b,
        Choice::ThumbCacheLimit(mb) => d.thumb_cache_limit_mb == mb,
        Choice::CloudStatus(b) => d.cloud_status == b,
        Choice::ToolbarBottom(b) => d.toolbar_bottom == b,
        Choice::InterceptShowInFolder(b) => d.intercept_show_in_folder == b,
        Choice::BrowseZip(b) => d.browse_zip == b,
        Choice::ShellExtensions(b) => d.shell_extensions == b,
        Choice::MenuQuickActions(b) => d.menu_quick_actions == b,
        Choice::PdfInternetThumbs(b) => d.pdf_internet_thumbs == b,
        Choice::QuickPreviewSpace(b) => d.quick_preview_space == b,
        Choice::AutoPreviewPane(b) => d.auto_preview_pane == b,
        Choice::OfficePreviewHandler(b) => d.office_preview_handler == b,
        Choice::PreviewTextSize(sz) => d.preview_text_size == sz,
        Choice::PreviewPretty(b) => d.preview_pretty == b,
        Choice::PreviewMarkdown(b) => d.preview_markdown == b,
        Choice::PreviewMuteVideo(b) => d.preview_mute_video == b,
        Choice::ConfirmRecycle(b) => d.confirm_recycle == b,
        Choice::Language(l) => d.lang == l,
        Choice::SearchIndex(b) => d.search_index == b,
        Choice::IndexSystemFolders(b) => d.index_system_folders == b,
        Choice::IndexPaused(b) => d.index_paused == b,
        Choice::RememberHistory(b) => d.remember_history == b,
        Choice::GitStatus(b) => d.git_status == b,
        Choice::Autostart(b) => d.autostart == b,
        Choice::LauncherGlobal(b) => d.launcher_global_hotkey == b,
        Choice::DefaultFm(b) => d.default_fm == b,
        Choice::Install => d.installed,
        _ => false,
    }
}
