//! Address-bar "Super Menu" quick-jump dropdown model, layout, painting, keyboard navigation,
//! and root icon lookup.

#[path = "super_menu_ctl.rs"]
mod ctl;

use super::ctxmenu_ctl::{MenuKind, MenuState};
use super::*;
use crate::popup_menu::{self, CustomEntry};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum SuperTarget {
    Navigate(String),
    OpenFile(String),
    MapNetwork,
    Sub(SuperSubKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SuperSubKind {
    Recent,
    Bookmarks,
    Tags,
    Network,
}

#[derive(Clone, Debug)]
pub(super) struct SuperSub {
    pub row_idx: usize,
    pub items: Vec<CustomEntry>,
    pub targets: Vec<Option<SuperTarget>>,
    pub hot: Option<usize>,
}

#[derive(Clone, Debug)]
pub(super) struct SuperMenuState {
    pub items: Vec<CustomEntry>,
    pub targets: Vec<Option<SuperTarget>>,
    pub hot: Option<usize>,
    pub sub: Option<SuperSub>,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub win_w: f32,
    pub win_h: f32,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelLayout {
    pub surf_x: f32,
    pub surf_y: f32,
    pub surf_w: f32,
    pub surf_h: f32,
    pub main_ox: f32,
    pub main_oy: f32,
    pub main_w: f32,
    pub main_h: f32,
    pub sub: Option<(f32, f32, f32, f32)>,
}

pub fn root_glyph(cur: &str, drives: &[luna_core::places::Drive]) -> &'static str {
    if cur == crate::home::HOME {
        "\u{E80F}"
    } else if cur == crate::recycle::RECYCLE_BIN {
        "\u{E74D}"
    } else if cur.eq_ignore_ascii_case(crate::recycle::NETWORK_SHELL) {
        "\u{E8CE}"
    } else if cur.starts_with(luna_core::tags::TAG_PREFIX) {
        "\u{E8EC}"
    } else if luna_core::shell_ns::is_wsl_root(cur) {
        "\u{E756}"
    } else if luna_core::wpd_path::is_mtp_path(cur) {
        "\u{E8EA}"
    } else {
        let lower = cur.to_ascii_lowercase();
        drives
            .iter()
            .find(|d| {
                let prefix = d.root.trim_end_matches('\\').to_ascii_lowercase();
                !prefix.is_empty() && lower.starts_with(&prefix)
            })
            .map_or("\u{F12B}", |d| crate::paint::drive_glyph(d.kind))
    }
}

pub fn compute_layout(st: &SuperMenuState) -> PanelLayout {
    let s = st.scale;
    let (mw, mh) = popup_menu::size(&st.items, s);
    let main_x = st.anchor_x.clamp(4.0, (st.win_w - mw - 4.0).max(4.0));
    let main_y = st.anchor_y.clamp(4.0, (st.win_h - mh - 4.0).max(4.0));
    let Some(sub) = st.sub.as_ref() else {
        return PanelLayout {
            surf_x: main_x,
            surf_y: main_y,
            surf_w: mw,
            surf_h: mh,
            main_ox: 0.0,
            main_oy: 0.0,
            main_w: mw,
            main_h: mh,
            sub: None,
        };
    };
    let (sw, sh) = popup_menu::size(&sub.items, s);
    let gap = 2.0 * s;
    let right_x = main_x + mw + gap;
    let sub_x = if right_x + sw <= st.win_w - 4.0 {
        right_x
    } else {
        (main_x - gap - sw).max(4.0)
    };
    let row_y = popup_menu::row_bounds(&st.items, s)
        .get(sub.row_idx)
        .map_or(0.0, |&(top, _)| top);
    let sub_y = (main_y + row_y - 4.0 * s).clamp(4.0, (st.win_h - sh - 4.0).max(4.0));
    let x0 = main_x.min(sub_x);
    let y0 = main_y.min(sub_y);
    let x1 = (main_x + mw).max(sub_x + sw);
    let y1 = (main_y + mh).max(sub_y + sh);
    PanelLayout {
        surf_x: x0,
        surf_y: y0,
        surf_w: x1 - x0,
        surf_h: y1 - y0,
        main_ox: main_x - x0,
        main_oy: main_y - y0,
        main_w: mw,
        main_h: mh,
        sub: Some((sub_x - x0, sub_y - y0, sw, sh)),
    }
}

pub(super) fn leaf_name(p: &str) -> String {
    crate::app::path::segments(p)
        .last()
        .map_or_else(|| p.to_owned(), |(l, _)| l.clone())
}

pub(super) fn push_action(
    items: &mut Vec<CustomEntry>,
    targets: &mut Vec<Option<SuperTarget>>,
    id: &mut u32,
    label: String,
    glyph: &'static str,
    tgt: SuperTarget,
) {
    items.push(Some(popup_menu::CustomItem::action(*id, label, glyph)));
    targets.push(Some(tgt));
    *id += 1;
}

impl SuperMenuState {
    pub fn total_size(&self) -> (f32, f32) {
        let lay = compute_layout(self);
        (lay.surf_w, lay.surf_h)
    }
}

impl App {
    pub(super) fn paint_super_menu(&self, st: &SuperMenuState) -> Result<()> {
        let lay = compute_layout(st);
        let st_copy = st.clone();
        let paint = move |p: &mut luna_ui::Painter, _w: f32, _h: f32| {
            popup_menu::paint_panel(
                p,
                &st_copy.items,
                st_copy.hot,
                lay.main_ox,
                lay.main_oy,
                lay.main_w,
                lay.main_h,
            );
            if let (Some(sub), Some((sx, sy, sw, sh))) = (st_copy.sub.as_ref(), lay.sub) {
                popup_menu::paint_panel(p, &sub.items, sub.hot, sx, sy, sw, sh);
            }
        };
        let at = Some((
            lay.surf_x,
            lay.surf_y,
            lay.surf_w.ceil() as u32,
            lay.surf_h.ceil() as u32,
        ));
        self.scene.paint_popup(&self.gpu, &self.fonts, at, &paint)
    }

    pub(super) fn super_menu_key(&mut self, vk: VIRTUAL_KEY) -> Result<bool> {
        match vk {
            VK_ESCAPE => {
                self.close_menu()?;
                self.request_frame();
            }
            VK_LEFT => {
                if let Some(MenuState {
                    kind: MenuKind::Super(ref mut st),
                    ..
                }) = self.menu
                {
                    if let Some(sub) = st.sub.take() {
                        st.hot = Some(sub.row_idx);
                    }
                }
                self.paint_menu()?;
                self.request_frame();
            }
            VK_RIGHT => {
                let open = self.menu.as_ref().and_then(|m| match &m.kind {
                    MenuKind::Super(st) => st.hot.and_then(|i| match st.targets.get(i) {
                        Some(&Some(SuperTarget::Sub(k))) => Some((i, k)),
                        _ => None,
                    }),
                    _ => None,
                });
                if let Some((i, kind)) = open {
                    let mut sub = self.build_super_sub(i, kind);
                    sub.hot = popup_menu::step(&sub.items, None, true);
                    if let Some(MenuState {
                        kind: MenuKind::Super(ref mut st),
                        ..
                    }) = self.menu
                    {
                        st.sub = Some(sub);
                    }
                    self.paint_menu()?;
                    self.request_frame();
                }
            }
            VK_UP | VK_DOWN => {
                let down = vk == VK_DOWN;
                if let Some(MenuState {
                    kind: MenuKind::Super(ref mut st),
                    ..
                }) = self.menu
                {
                    if let Some(sub) = st.sub.as_mut().filter(|s| s.hot.is_some()) {
                        sub.hot = popup_menu::step(&sub.items, sub.hot, down);
                    } else {
                        st.hot = popup_menu::step(&st.items, st.hot, down);
                        st.sub = None;
                    }
                }
                self.paint_menu()?;
                self.request_frame();
            }
            VK_RETURN | VK_SPACE => {
                let tgt = self.menu.as_ref().and_then(|m| match &m.kind {
                    MenuKind::Super(st) => {
                        if let Some(sub) = st.sub.as_ref().filter(|s| s.hot.is_some()) {
                            sub.hot
                                .and_then(|i| sub.targets.get(i))
                                .and_then(|t| t.clone())
                        } else {
                            st.hot
                                .and_then(|i| st.targets.get(i))
                                .and_then(|t| t.clone())
                        }
                    }
                    _ => None,
                });
                if let Some(t) = tgt {
                    return self.exec_super_target(t);
                }
            }
            _ => {}
        }
        Ok(true)
    }

    pub(super) fn exec_super_target(&mut self, tgt: SuperTarget) -> Result<bool> {
        match tgt {
            SuperTarget::Sub(kind) => {
                let idx = self.menu.as_ref().and_then(|m| match &m.kind {
                    MenuKind::Super(st) => st.hot,
                    _ => None,
                });
                if let Some(i) = idx {
                    let mut sub = self.build_super_sub(i, kind);
                    sub.hot = popup_menu::step(&sub.items, None, true);
                    if let Some(MenuState {
                        kind: MenuKind::Super(ref mut st),
                        ..
                    }) = self.menu
                    {
                        st.sub = Some(sub);
                    }
                    self.paint_menu()?;
                    self.request_frame();
                }
                return Ok(true);
            }
            SuperTarget::Navigate(p) => {
                self.close_menu()?;
                self.navigate(p, true);
            }
            SuperTarget::OpenFile(p) => {
                self.close_menu()?;
                self.open_default_file(&p);
            }
            SuperTarget::MapNetwork => {
                self.close_menu()?;
                self.map_network_drive();
            }
        }
        self.dirty_chrome = true;
        self.request_frame_ok().map(|()| true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::popup_menu::CustomItem;
    use luna_core::places::{Drive, DriveKind};

    #[test]
    fn sub_flips_left_when_near_right_window_edge() {
        let items = vec![
            Some(CustomItem::action(1, "Home", "\u{E80F}")),
            Some(CustomItem::submenu(2, "Recent", "\u{E81C}")),
        ];
        let st = SuperMenuState {
            items,
            targets: vec![None, Some(SuperTarget::Sub(SuperSubKind::Recent))],
            hot: Some(1),
            sub: Some(SuperSub {
                row_idx: 1,
                items: vec![Some(CustomItem::action(1, "Work", "\u{F12B}"))],
                targets: vec![None],
                hot: None,
            }),
            anchor_x: 320.0,
            anchor_y: 50.0,
            win_w: 500.0,
            win_h: 400.0,
            scale: 1.0,
        };
        let lay = compute_layout(&st);
        let (sx, _, _, _) = lay.sub.expect("submenu present");
        assert!(sx < lay.main_ox, "submenu flips left when right overflows");
        assert_eq!(lay.main_ox - (sx + popup_menu::WIDTH_DIP), 2.0);
    }

    #[test]
    fn resolves_root_glyph_by_path_or_drive_kind() {
        let drives = vec![Drive {
            root: "E:\\".into(),
            label: "USB".into(),
            kind: DriveKind::Removable,
            total: 0,
            free: 0,
        }];
        assert_eq!(root_glyph(crate::home::HOME, &drives), "\u{E80F}");
        assert_eq!(root_glyph("E:\\Projects", &drives), "\u{E88E}");
        assert_eq!(root_glyph("D:\\Work", &drives), "\u{F12B}");
    }
}
