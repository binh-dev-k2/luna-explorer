//! Shared interactive state & hit-testing for rich previews (Preview Pane and Quick Preview).

use std::collections::HashMap;
use std::sync::mpsc::Receiver;

use luna_core::preview_zip::ZipInner;
use luna_core::CancelToken;
use luna_render::RectF;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteFontCollection1, IDWriteInMemoryFontFileLoader,
};

#[derive(Clone, Debug, PartialEq)]
pub enum PreviewAction {
    ToggleHex,
    MediaPlayPause,
    MediaSeekFrac(f32),
    MediaMute,
    MediaVolFrac(f32),
    FontPrevFace,
    FontNextFace,
    HexPrevPage,
    HexNextPage,
    HexJumpFocus,
    HexCopyHex,
    HexCopyText,
    HexSelectRow(usize),
    SignComputeSha,
    SignCancelSha,
    SignLookupVt(String),
    ZipSelectEntry(String),
    MdOpenLink(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShaState {
    Idle,
    Running { done: u64, total: u64 },
    Done(String),
    Failed,
}

pub enum ShaMsg {
    Progress { gen: u64, done: u64, total: u64 },
    Done { gen: u64, hash: Option<String> },
}

pub struct FontCollectionCache {
    pub path: String,
    pub factory: IDWriteFactory,
    pub loader: IDWriteInMemoryFontFileLoader,
    pub collection: Option<IDWriteFontCollection1>,
}

impl Drop for FontCollectionCache {
    fn drop(&mut self) {
        self.collection = None;
        // SAFETY: Releases font collection before unregistering the loader on its owning factory.
        let _ = unsafe { self.factory.UnregisterFontFileLoader(&self.loader) };
    }
}

pub struct PreviewUiState {
    pub scroll_y: f32,
    pub max_scroll: f32,
    pub focused: bool,
    pub force_hex: bool,
    pub hex_offset_input: String,
    pub hex_editing: bool,
    pub hex_window_start: u64,
    pub hex_bytes: Vec<u8>,
    pub hex_sel_row: Option<usize>,
    pub font_face_idx: usize,
    pub font_cache: Option<FontCollectionCache>,
    pub sha_state: ShaState,
    pub sha_gen: u64,
    pub sha_cancel: Option<CancelToken>,
    pub sha_rx: Option<Receiver<ShaMsg>>,
    pub zip_selected: Option<String>,
    pub zip_inner: Option<ZipInner>,
    pub zip_gen: u64,
    pub zip_rx: Option<Receiver<(u64, String, ZipInner)>>,
    pub md_images: HashMap<String, Option<ID2D1Bitmap1>>,
    pub hits: Vec<(RectF, PreviewAction)>,
    pub hot: Option<PreviewAction>,
    pub seeking: bool,
    pub vol_dragging: bool,
}

impl Default for PreviewUiState {
    fn default() -> Self {
        Self {
            scroll_y: 0.0,
            max_scroll: 0.0,
            focused: false,
            force_hex: false,
            hex_offset_input: "0x0".to_owned(),
            hex_editing: false,
            hex_window_start: 0,
            hex_bytes: Vec::new(),
            hex_sel_row: None,
            font_face_idx: 0,
            font_cache: None,
            sha_state: ShaState::Idle,
            sha_gen: 0,
            sha_cancel: None,
            sha_rx: None,
            zip_selected: None,
            zip_inner: None,
            zip_gen: 0,
            zip_rx: None,
            md_images: HashMap::new(),
            hits: Vec::new(),
            hot: None,
            seeking: false,
            vol_dragging: false,
        }
    }
}

impl PreviewUiState {
    /// Resets per-file transient state when selecting a new item (keeps `force_hex` = false).
    pub fn reset_for_new_file(&mut self, keep_hex_toggle: bool) {
        self.scroll_y = 0.0;
        self.max_scroll = 0.0;
        if !keep_hex_toggle {
            self.force_hex = false;
        }
        self.hex_offset_input = "0x0".to_owned();
        self.hex_editing = false;
        self.hex_window_start = 0;
        self.hex_bytes.clear();
        self.hex_sel_row = None;
        self.font_face_idx = 0;
        self.font_cache = None;
        if let Some(c) = self.sha_cancel.take() {
            c.cancel();
        }
        self.sha_state = ShaState::Idle;
        self.sha_rx = None;
        self.sha_gen = self.sha_gen.wrapping_add(1);
        self.zip_selected = None;
        self.zip_inner = None;
        self.zip_rx = None;
        self.zip_gen = self.zip_gen.wrapping_add(1);
        self.md_images.clear();
        self.hits.clear();
        self.hot = None;
        self.seeking = false;
        self.vol_dragging = false;
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<PreviewAction> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)
            .map(|(_, a)| a.clone())
    }

    pub fn scroll_by(&mut self, dy: f32) -> bool {
        let prev = self.scroll_y;
        self.scroll_y = (self.scroll_y + dy).clamp(0.0, self.max_scroll.max(0.0));
        (self.scroll_y - prev).abs() >= 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use luna_render::px_rect;

    #[test]
    fn scroll_clamps_and_hit_test_picks_topmost() {
        let mut ui = PreviewUiState {
            max_scroll: 100.0,
            ..Default::default()
        };
        assert!(ui.scroll_by(40.0));
        assert_eq!(ui.scroll_y, 40.0);
        assert!(ui.scroll_by(200.0));
        assert_eq!(ui.scroll_y, 100.0);
        assert!(!ui.scroll_by(50.0));

        ui.hits
            .push((px_rect(0.0, 0.0, 100.0, 40.0), PreviewAction::HexPrevPage));
        ui.hits
            .push((px_rect(10.0, 5.0, 50.0, 25.0), PreviewAction::HexNextPage));
        assert_eq!(ui.hit_test(20.0, 15.0), Some(PreviewAction::HexNextPage));
        assert_eq!(ui.hit_test(80.0, 15.0), Some(PreviewAction::HexPrevPage));
        assert_eq!(ui.hit_test(150.0, 15.0), None);
    }

    #[test]
    fn reset_clears_transient_state_and_bumps_gens() {
        let mut ui = PreviewUiState {
            force_hex: true,
            scroll_y: 55.0,
            hex_editing: true,
            sha_gen: 3,
            zip_gen: 7,
            ..Default::default()
        };
        ui.reset_for_new_file(true);
        assert!(ui.force_hex);
        assert_eq!(ui.scroll_y, 0.0);
        assert!(!ui.hex_editing);
        assert_eq!(ui.sha_gen, 4);
        assert_eq!(ui.zip_gen, 8);
        ui.reset_for_new_file(false);
        assert!(!ui.force_hex);
    }
}
