//! Search scope selector menu and search result export / path copying.

use crate::app::{actions::OpResult, App, WM_OPDONE};
use crate::popup_menu::CustomItem;
use luna_core::clipboard;
use luna_core::search_query::{export_results, SearchScope};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const SCOPE_CUR: u32 = 1;
const SCOPE_SUB: u32 = 2;
const SCOPE_ALL: u32 = 3;
const COPY_PATHS: u32 = 4;
const EXPORT_RES: u32 = 5;

impl App {
    pub(in crate::app) fn open_search_scope_menu(&mut self) -> Result<()> {
        if self.is_home() {
            return Ok(());
        }
        let (sa, sb) = crate::layout::search_scope_x(self.scene.width as f32, self.scene.scale);
        let top = self.scene.toolbar_y() as f32 + self.scene.toolbar_row_h() as f32;
        let mut pt = POINT {
            x: sa as i32,
            y: top as i32,
        };
        let _ = sb;
        // SAFETY: Converts local toolbar coordinates to screen pixels for menu placement.
        let _ = unsafe { ClientToScreen(self.hwnd, &raw mut pt) };
        let cur = self.model.search_scope;
        let idx_on = crate::display::opts().search_index;
        let mark = |on| if on { "\u{E73E}" } else { "" };
        let mut items = vec![
            Some(CustomItem::action(
                SCOPE_CUR,
                "This folder",
                mark(cur == SearchScope::CurrentFolder),
            )),
            Some(CustomItem::action(
                SCOPE_SUB,
                "This folder & subfolders",
                mark(cur == SearchScope::Subfolders),
            )),
            Some(
                CustomItem::action(
                    SCOPE_ALL,
                    if idx_on {
                        "Everywhere"
                    } else {
                        "Everywhere (enable Search index in Settings)"
                    },
                    mark(cur == SearchScope::Everywhere),
                )
                .with_enabled(idx_on),
            ),
        ];
        if !self.model.entries.is_empty() {
            items.push(None);
            items.push(Some(CustomItem::action(
                COPY_PATHS,
                "Copy all paths",
                "\u{E71B}",
            )));
            items.push(Some(CustomItem::action(
                EXPORT_RES,
                "Export results\u{2026}",
                "\u{EDE1}",
            )));
        }
        self.open_custom_menu(
            pt,
            items,
            crate::app::ctxmenu_ctl::CustomAction::SearchScope,
        )
    }

    pub(in crate::app) fn on_search_scope_menu(&mut self, id: u32) -> Result<()> {
        let next = match id {
            SCOPE_CUR => Some(SearchScope::CurrentFolder),
            SCOPE_SUB => Some(SearchScope::Subfolders),
            SCOPE_ALL => Some(SearchScope::Everywhere),
            COPY_PATHS => {
                self.copy_search_paths();
                return Ok(());
            }
            EXPORT_RES => {
                self.export_search_results();
                return Ok(());
            }
            _ => None,
        };
        if let Some(sc) = next {
            self.model.search_scope = sc;
            self.dirty_toolbar = true;
            let q = self
                .model
                .searching
                .clone()
                .unwrap_or_else(|| self.model.filter().to_owned());
            if sc != SearchScope::CurrentFolder && !q.trim().is_empty() {
                return self.deep_search(q.trim());
            }
            if sc == SearchScope::CurrentFolder && self.model.searching.is_some() {
                let p = self.model.path.clone();
                self.navigate(p, false);
                self.apply_filter(&q);
            }
        }
        Ok(())
    }

    pub(in crate::app) fn copy_search_paths(&mut self) {
        let lines: Vec<String> = (0..self.model.entries.len())
            .filter_map(|i| self.entry_full_path(i))
            .collect();
        if lines.is_empty() {
            return;
        }
        self.flash = Some(match clipboard::set_text(self.hwnd, &lines.join("\r\n")) {
            Ok(()) => crate::i18n::ts("Copied").to_owned(),
            Err(e) => e.to_string(),
        });
        self.dirty_status = true;
        self.dirty_chrome = true;
    }

    pub(in crate::app) fn export_search_results(&mut self) {
        let rows: Vec<(String, u64, u64)> = (0..self.model.entries.len())
            .filter_map(|i| {
                let e = self.model.entries.get(i)?;
                let full = self.entry_full_path(i)?;
                Some((full, e.size, e.modified))
            })
            .collect();
        if rows.is_empty() {
            return;
        }
        let Some(dest) = luna_core::shellx::save_export_dialog(self.hwnd, "search-results") else {
            return;
        };
        let csv = dest.to_lowercase().ends_with(".csv");
        let count = rows.len();
        let tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let content = export_results(&rows, csv);
            let msg = match std::fs::write(&dest, content) {
                Ok(()) => Some(format!("Exported {count} items")),
                Err(e) => Some(e.to_string()),
            };
            let _ = tx.send(OpResult::Status { message: msg });
            // SAFETY: Wakes main window once file export completes off UI thread.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut std::ffi::c_void)),
                    WM_OPDONE,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
    }
}
