//! Serialization of [`Display`] to/from `Settings`, plus Windows system defaults (`SPI_GETCLIENTAREAANIMATION`).

use super::{Density, Display, SidebarSectionId, StartupMode, TextSize, DEFAULT_SIDEBAR_ORDER};
use crate::i18n::{self, Lang};
use crate::layout::View;
use luna_core::settings::Settings;
use luna_ui::palette::Mode;

/// Queries Windows `SPI_GETCLIENTAREAANIMATION`; returns `true` when system animations are on.
pub fn system_client_area_animation() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };
    let mut enabled: i32 = 1;
    // SAFETY: `enabled` is a local `BOOL` (`i32`) out-parameter for `SPI_GETCLIENTAREAANIMATION`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_err() || enabled != 0
}

fn flag(s: &Settings, key: &str, default: bool) -> bool {
    match s.get(key) {
        Some("1") => true,
        Some("0") => false,
        _ => default,
    }
}

fn bit(b: bool) -> &'static str {
    if b {
        "1"
    } else {
        "0"
    }
}

fn id_name(id: SidebarSectionId) -> &'static str {
    match id {
        SidebarSectionId::Pinned => "pinned",
        SidebarSectionId::Drives => "drives",
        SidebarSectionId::RecycleBin => "recycle",
        SidebarSectionId::Network => "network",
        SidebarSectionId::Linux => "linux",
        SidebarSectionId::Tags => "tags",
    }
}

fn parse_id(raw: &str) -> Option<SidebarSectionId> {
    match raw.trim() {
        "pinned" => Some(SidebarSectionId::Pinned),
        "drives" => Some(SidebarSectionId::Drives),
        "recycle" => Some(SidebarSectionId::RecycleBin),
        "network" => Some(SidebarSectionId::Network),
        "linux" => Some(SidebarSectionId::Linux),
        "tags" => Some(SidebarSectionId::Tags),
        _ => None,
    }
}

fn parse_sidebar_order(raw: Option<&str>) -> [SidebarSectionId; 6] {
    let mut out = Vec::with_capacity(6);
    if let Some(text) = raw {
        for part in text.split(',') {
            if let Some(id) = parse_id(part) {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
    }
    for def in DEFAULT_SIDEBAR_ORDER {
        if !out.contains(&def) {
            out.push(def);
        }
    }
    [out[0], out[1], out[2], out[3], out[4], out[5]]
}

fn parse_limit_mb(s: &Settings, def: u16) -> u16 {
    match s.get("thumb_cache_limit_mb").and_then(|v| v.parse().ok()) {
        Some(v @ (512 | 1024 | 2048 | 5120)) => v,
        _ => def,
    }
}

pub(super) fn load(s: &Settings) -> Display {
    let d = Display::default();
    let legacy_anim = s.get("smooth_animations").map(|v| v == "1");
    let smooth_scroll = s
        .get("smooth_scroll")
        .map_or_else(|| legacy_anim.unwrap_or(d.smooth_scroll), |v| v == "1");
    let reduce_motion = s.get("reduce_motion").map_or_else(
        || legacy_anim.map_or_else(|| !system_client_area_animation(), |a| !a),
        |v| v == "1",
    );
    let show_sidebar_tags = flag(s, "show_sidebar_tags", d.show_sidebar_tags);
    let mut hidden_mask = s
        .get("sidebar_hidden_mask")
        .and_then(|v| v.parse::<u8>().ok())
        .map_or(d.sidebar_hidden_mask, |v| v & 0x3F);
    if !show_sidebar_tags {
        hidden_mask |= 1u8 << (SidebarSectionId::Tags as u8);
    }
    Display {
        startup_mode: match s.get("startup_mode") {
            Some("last") => StartupMode::LastFolder,
            Some("tabs") => StartupMode::RestoreTabs,
            _ => StartupMode::Home,
        },
        per_folder_sort: flag(s, "per_folder_sort", d.per_folder_sort),
        per_folder_view: flag(s, "per_folder_view", d.per_folder_view),
        hidden: flag(s, "hidden", d.hidden),
        extensions: flag(s, "extensions", d.extensions),
        thumbnails: flag(s, "thumbnails", d.thumbnails),
        confirm_recycle: flag(s, "confirm_recycle", d.confirm_recycle),
        theme: match s.get("theme") {
            Some("light") => Mode::Light,
            Some("dark") => Mode::Dark,
            _ => Mode::System,
        },
        density: match s.get("density") {
            Some("compact") => Density::Compact,
            Some("spacious") => Density::Spacious,
            _ => Density::Normal,
        },
        visual_effects: flag(s, "visual_effects", d.visual_effects),
        smooth_scroll,
        reduce_motion,
        view: match s.get("view") {
            Some("grid") => View::Grid,
            Some("columns") => View::Columns,
            _ => View::Details,
        },
        lang: match s.get("language") {
            Some("vi") => Lang::Vietnamese,
            Some("en") => Lang::English,
            _ => i18n::system_lang(),
        },
        sidebar_collapsed: flag(s, "sidebar_collapsed", d.sidebar_collapsed),
        sidebar_sections_collapsed: s
            .get("sidebar_sections_collapsed")
            .and_then(|v| v.parse::<u8>().ok())
            .map_or(d.sidebar_sections_collapsed, |v| v & 0x07),
        thumb_size: s
            .get("thumb_size")
            .and_then(|v| v.parse::<u16>().ok())
            .map_or(d.thumb_size, |v| {
                v.clamp(crate::grid::MIN_THUMB_DIP, crate::grid::MAX_THUMB_DIP)
            }),
        show_home_recent: flag(s, "show_home_recent", d.show_home_recent),
        show_sidebar_tags,
        dir_sizes: flag(s, "dir_sizes", d.dir_sizes),
        thumb_disk_cache: flag(s, "thumb_disk_cache", d.thumb_disk_cache),
        thumb_cache_limit_mb: parse_limit_mb(s, d.thumb_cache_limit_mb),
        cloud_status: flag(s, "cloud_status", d.cloud_status),
        toolbar_bottom: flag(s, "toolbar_bottom", d.toolbar_bottom),
        sidebar_order: parse_sidebar_order(s.get("sidebar_order")),
        sidebar_hidden_mask: hidden_mask,
        intercept_show_in_folder: flag(s, "intercept_show_in_folder", d.intercept_show_in_folder),
        browse_zip: flag(s, "browse_zip", d.browse_zip),
        shell_extensions: flag(s, "shell_extensions", d.shell_extensions),
        menu_quick_actions: flag(s, "menu_quick_actions", d.menu_quick_actions),
        pdf_internet_thumbs: flag(s, "pdf_internet_thumbs", d.pdf_internet_thumbs),
        quick_preview_space: flag(s, "quick_preview_space", d.quick_preview_space),
        auto_preview_pane: flag(s, "auto_preview_pane", d.auto_preview_pane),
        office_preview_handler: flag(s, "office_preview_handler", d.office_preview_handler),
        preview_text_size: match s.get("preview_text_size") {
            Some("small") => TextSize::Small,
            Some("large") => TextSize::Large,
            _ => TextSize::Medium,
        },
        preview_pretty: flag(s, "preview_pretty", d.preview_pretty),
        preview_markdown: flag(s, "preview_markdown", d.preview_markdown),
        preview_mute_video: flag(s, "preview_mute_video", d.preview_mute_video),
        search_index: flag(s, "search_index", d.search_index),
        index_system_folders: s.get("index_system_folders").map_or_else(
            || s.get("index_system_cache").is_some_and(|v| v == "0"),
            |v| v == "1",
        ),
        index_paused: flag(s, "index_paused", d.index_paused),
        remember_history: flag(s, "remember_history", d.remember_history),
        git_status: flag(s, "git_status", d.git_status),
        split_ratio_pct: s
            .get("split_ratio_pct")
            .and_then(|v| v.parse::<u8>().ok())
            .map_or(d.split_ratio_pct, |v| v.clamp(25, 75)),
        launcher_global_hotkey: flag(s, "launcher_global_hotkey", d.launcher_global_hotkey),
        default_fm: false,
        installed: false,
        autostart: false,
        wsl_available: false,
    }
}

pub(super) fn store(d: &Display, s: &mut Settings) {
    s.set(
        "startup_mode",
        match d.startup_mode {
            StartupMode::Home => "home",
            StartupMode::LastFolder => "last",
            StartupMode::RestoreTabs => "tabs",
        },
    );
    s.set("per_folder_sort", bit(d.per_folder_sort));
    s.set("per_folder_view", bit(d.per_folder_view));
    s.set("hidden", bit(d.hidden));
    s.set("extensions", bit(d.extensions));
    s.set("thumbnails", bit(d.thumbnails));
    s.set("confirm_recycle", bit(d.confirm_recycle));
    s.set("sidebar_collapsed", bit(d.sidebar_collapsed));
    s.set(
        "sidebar_sections_collapsed",
        &d.sidebar_sections_collapsed.to_string(),
    );
    s.set("thumb_size", &d.thumb_size.to_string());
    s.set("show_home_recent", bit(d.show_home_recent));
    s.set("show_sidebar_tags", bit(d.show_sidebar_tags));
    s.set("dir_sizes", bit(d.dir_sizes));
    s.set("thumb_disk_cache", bit(d.thumb_disk_cache));
    s.set("thumb_cache_limit_mb", &d.thumb_cache_limit_mb.to_string());
    s.set("cloud_status", bit(d.cloud_status));
    s.set("toolbar_bottom", bit(d.toolbar_bottom));
    let order: Vec<&str> = d.sidebar_order.iter().copied().map(id_name).collect();
    s.set("sidebar_order", &order.join(","));
    s.set("sidebar_hidden_mask", &d.sidebar_hidden_mask.to_string());
    s.set("intercept_show_in_folder", bit(d.intercept_show_in_folder));
    s.set("browse_zip", bit(d.browse_zip));
    s.set("shell_extensions", bit(d.shell_extensions));
    s.set("menu_quick_actions", bit(d.menu_quick_actions));
    s.set("pdf_internet_thumbs", bit(d.pdf_internet_thumbs));
    s.set("quick_preview_space", bit(d.quick_preview_space));
    s.set("auto_preview_pane", bit(d.auto_preview_pane));
    s.set("office_preview_handler", bit(d.office_preview_handler));
    s.set(
        "preview_text_size",
        match d.preview_text_size {
            TextSize::Small => "small",
            TextSize::Medium => "medium",
            TextSize::Large => "large",
        },
    );
    s.set("preview_pretty", bit(d.preview_pretty));
    s.set("preview_markdown", bit(d.preview_markdown));
    s.set("preview_mute_video", bit(d.preview_mute_video));
    s.set("search_index", bit(d.search_index));
    s.set("index_system_folders", bit(d.index_system_folders));
    s.set("index_paused", bit(d.index_paused));
    s.set("remember_history", bit(d.remember_history));
    s.set("git_status", bit(d.git_status));
    s.set("split_ratio_pct", &d.split_ratio_pct.to_string());
    s.set("launcher_global_hotkey", bit(d.launcher_global_hotkey));
    s.set("visual_effects", bit(d.visual_effects));
    s.set("smooth_scroll", bit(d.smooth_scroll));
    s.set("reduce_motion", bit(d.reduce_motion));
    s.set(
        "theme",
        match d.theme {
            Mode::System => "system",
            Mode::Light => "light",
            Mode::Dark => "dark",
        },
    );
    s.set(
        "density",
        match d.density {
            Density::Compact => "compact",
            Density::Normal => "normal",
            Density::Spacious => "spacious",
        },
    );
    s.set(
        "view",
        match d.view {
            View::Details => "details",
            View::Grid => "grid",
            View::Columns => "columns",
        },
    );
    s.set(
        "language",
        match d.lang {
            Lang::English => "en",
            Lang::Vietnamese => "vi",
        },
    );
}

#[cfg(test)]
#[path = "display_prefs_tests.rs"]
mod tests;
