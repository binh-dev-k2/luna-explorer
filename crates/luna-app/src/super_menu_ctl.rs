//! Builder and pointer interaction for the address-bar Super Menu and its cascaded submenus.

use std::collections::HashSet;

use super::{
    compute_layout, leaf_name, push_action, SuperMenuState, SuperSub, SuperSubKind, SuperTarget,
};
use crate::app::ctxmenu_ctl::{MenuKind, MenuState};
use crate::app::{App, HOME};
use crate::i18n::{tr_owned, ts};
use crate::popup_menu::{self, CustomEntry, CustomItem};
use windows::core::Result;

impl App {
    pub(in crate::app) fn open_super_menu(&mut self) -> Result<()> {
        self.end_edit()?;
        let mut items: Vec<CustomEntry> = Vec::new();
        let mut targets: Vec<Option<SuperTarget>> = Vec::new();
        let mut id = 1u32;
        push_action(
            &mut items,
            &mut targets,
            &mut id,
            ts("Home").to_owned(),
            "\u{E80F}",
            SuperTarget::Navigate(HOME.to_owned()),
        );
        for p in &self.places {
            push_action(
                &mut items,
                &mut targets,
                &mut id,
                ts(p.label).to_owned(),
                crate::paint::place_glyph(p.kind),
                SuperTarget::Navigate(p.path.clone()),
            );
        }
        push_action(
            &mut items,
            &mut targets,
            &mut id,
            ts("Recycle Bin").to_owned(),
            "\u{E74D}",
            SuperTarget::Navigate(crate::recycle::RECYCLE_BIN.to_owned()),
        );
        items.push(None);
        targets.push(None);
        for d in &self.drives {
            push_action(
                &mut items,
                &mut targets,
                &mut id,
                tr_owned(&d.title()),
                crate::paint::drive_glyph(d.kind),
                SuperTarget::Navigate(d.root.clone()),
            );
        }
        for dev in &self.mtp.devices {
            push_action(
                &mut items,
                &mut targets,
                &mut id,
                dev.name.clone(),
                "\u{E8EA}",
                SuperTarget::Navigate(luna_core::wpd_path::device_root(&dev.id)),
            );
        }
        items.push(None);
        targets.push(None);
        for (lbl, glyph, kind) in [
            ("Recent", "\u{E81C}", SuperSubKind::Recent),
            ("Pinned & Favorites", "\u{E728}", SuperSubKind::Bookmarks),
            ("Tags", "\u{E8EC}", SuperSubKind::Tags),
            ("Network", "\u{E8CE}", SuperSubKind::Network),
        ] {
            items.push(Some(CustomItem::submenu(id, ts(lbl), glyph)));
            targets.push(Some(SuperTarget::Sub(kind)));
            id += 1;
        }
        let s = self.scene.scale;
        let (sma, _) = crate::layout::super_menu_x(s);
        let anchor_y = if crate::display::opts().toolbar_bottom {
            (self.scene.toolbar_y() as f32 - popup_menu::size(&items, s).1 - 4.0 * s).max(4.0)
        } else {
            (self.scene.toolbar_y() + self.scene.toolbar_row_h()) as f32 + 2.0 * s
        };
        let state = SuperMenuState {
            items,
            targets,
            hot: None,
            sub: None,
            anchor_x: sma,
            anchor_y,
            win_w: self.scene.width as f32,
            win_h: self.scene.height as f32,
            scale: s,
        };
        let lay = compute_layout(&state);
        self.menu = Some(MenuState {
            kind: MenuKind::Super(Box::new(state)),
            x: lay.surf_x,
            y: lay.surf_y,
            hot: None,
            hover_pt: None,
        });
        self.paint_menu()?;
        self.request_frame_ok()
    }

    pub(super) fn build_super_sub(&self, row_idx: usize, kind: SuperSubKind) -> SuperSub {
        let mut items = Vec::new();
        let mut targets = Vec::new();
        let mut id = 1u32;
        match kind {
            SuperSubKind::Recent => {
                let mut seen = HashSet::new();
                for r in &self.recent {
                    if !seen.insert(r.target.to_ascii_lowercase()) {
                        continue;
                    }
                    let glyph = if r.is_dir { "\u{F12B}" } else { "\u{E8A5}" };
                    let tgt = if r.is_dir {
                        SuperTarget::Navigate(r.target.clone())
                    } else {
                        SuperTarget::OpenFile(r.target.clone())
                    };
                    push_action(
                        &mut items,
                        &mut targets,
                        &mut id,
                        r.name.clone(),
                        glyph,
                        tgt,
                    );
                    if items.len() >= 12 {
                        break;
                    }
                }
                if items.is_empty() {
                    items.push(Some(
                        CustomItem::action(1, ts("No recent items"), "").with_enabled(false),
                    ));
                    targets.push(None);
                }
            }
            SuperSubKind::Bookmarks => {
                for p in &self.prefs.pins {
                    push_action(
                        &mut items,
                        &mut targets,
                        &mut id,
                        leaf_name(p),
                        "\u{E718}",
                        SuperTarget::Navigate(p.clone()),
                    );
                }
                if !self.prefs.pins.is_empty() && !self.prefs.favorites.is_empty() {
                    items.push(None);
                    targets.push(None);
                }
                for f in &self.prefs.favorites {
                    push_action(
                        &mut items,
                        &mut targets,
                        &mut id,
                        leaf_name(f),
                        "\u{E735}",
                        SuperTarget::Navigate(f.clone()),
                    );
                }
                if items.is_empty() {
                    items.push(Some(
                        CustomItem::action(1, ts("No pinned folders"), "").with_enabled(false),
                    ));
                    targets.push(None);
                }
            }
            SuperSubKind::Tags => {
                for d in self.view2.tags.store.defs() {
                    push_action(
                        &mut items,
                        &mut targets,
                        &mut id,
                        tr_owned(&d.name),
                        "\u{E8EC}",
                        SuperTarget::Navigate(format!("{}{}", luna_core::tags::TAG_PREFIX, d.id)),
                    );
                }
                if items.is_empty() {
                    items.push(Some(
                        CustomItem::action(1, ts("No tags yet"), "").with_enabled(false),
                    ));
                    targets.push(None);
                }
            }
            SuperSubKind::Network => {
                push_action(
                    &mut items,
                    &mut targets,
                    &mut id,
                    ts("Open Network").to_owned(),
                    "\u{E8CE}",
                    SuperTarget::Navigate(crate::recycle::NETWORK_SHELL.to_owned()),
                );
                for d in &self.drives {
                    if d.kind == luna_core::places::DriveKind::Network {
                        push_action(
                            &mut items,
                            &mut targets,
                            &mut id,
                            tr_owned(&d.title()),
                            "\u{E8CE}",
                            SuperTarget::Navigate(d.root.clone()),
                        );
                    }
                }
                items.push(None);
                targets.push(None);
                push_action(
                    &mut items,
                    &mut targets,
                    &mut id,
                    ts("Map network drive\u{2026}").to_owned(),
                    "\u{E710}",
                    SuperTarget::MapNetwork,
                );
            }
        }
        SuperSub {
            row_idx,
            items,
            targets,
            hot: None,
        }
    }

    pub(in crate::app) fn super_menu_hover(&mut self, x: f32, y: f32) -> Result<bool> {
        use crate::app::menu_corridor::{should_keep_cascade_sub, CascadeRects};
        let (sub_hit, keep_open, open_sub, main_hit, cur_sub_row, sub_was_hot, cur_hot) = {
            let Some(MenuState {
                kind: MenuKind::Super(ref st),
                hover_pt,
                ..
            }) = self.menu
            else {
                return Ok(false);
            };
            let lay = compute_layout(st);
            let (rx, ry) = (x - lay.surf_x, y - lay.surf_y);
            let sub_hit = st
                .sub
                .as_ref()
                .zip(lay.sub)
                .and_then(|(sub, (sx, sy, _, _))| {
                    popup_menu::hit(&sub.items, st.scale, rx - sx, ry - sy)
                });
            let row_y = st
                .sub
                .as_ref()
                .and_then(|sub| {
                    popup_menu::row_bounds(&st.items, st.scale)
                        .get(sub.row_idx)
                        .copied()
                })
                .unwrap_or((0.0, 0.0));
            let keep_open = lay.sub.is_some_and(|sub_r| {
                should_keep_cascade_sub(
                    (x, y),
                    hover_pt,
                    CascadeRects {
                        surf_x: lay.surf_x,
                        surf_y: lay.surf_y,
                        main_local: (lay.main_ox, lay.main_oy, lay.main_w, lay.main_h),
                        sub_local: sub_r,
                        row_y_local: row_y,
                    },
                )
            });
            let main_hit = popup_menu::hit(&st.items, st.scale, rx - lay.main_ox, ry - lay.main_oy);
            let open_sub =
                main_hit.and_then(|i| match st.targets.get(i).and_then(|t| t.as_ref()) {
                    Some(&SuperTarget::Sub(kind)) => Some((i, kind)),
                    _ => None,
                });
            let sb = st.sub.as_ref();
            (
                sub_hit,
                keep_open,
                open_sub,
                main_hit,
                sb.map(|s| s.row_idx),
                sb.is_some_and(|s| s.hot.is_some()),
                st.hot,
            )
        };
        if let Some(m) = self.menu.as_mut() {
            m.hover_pt = Some((x, y));
        }
        if let Some(sh) = sub_hit {
            if let Some(MenuState {
                kind: MenuKind::Super(ref mut st),
                ..
            }) = self.menu
            {
                if st.sub.as_ref().is_some_and(|s| s.hot != Some(sh)) {
                    if let Some(sub) = st.sub.as_mut() {
                        sub.hot = Some(sh);
                    }
                    st.hot = st.sub.as_ref().map(|s| s.row_idx);
                    self.paint_menu()?;
                    self.request_frame();
                }
            }
            return Ok(true);
        }
        if keep_open && open_sub.map(|(i, _)| i) != cur_sub_row {
            if sub_was_hot {
                if let Some(MenuState {
                    kind: MenuKind::Super(ref mut st),
                    ..
                }) = self.menu
                {
                    if let Some(sub) = st.sub.as_mut() {
                        sub.hot = None;
                    }
                }
                self.paint_menu()?;
                self.request_frame();
            }
            return Ok(true);
        }
        let need_new_sub = open_sub.map(|(i, _)| i) != cur_sub_row;
        if need_new_sub || cur_hot != main_hit || sub_was_hot {
            let built_sub = open_sub.map(|(i, k)| self.build_super_sub(i, k));
            if let Some(MenuState {
                kind: MenuKind::Super(ref mut st),
                ..
            }) = self.menu
            {
                st.hot = main_hit;
                st.sub = built_sub;
                let lay2 = compute_layout(st);
                if let Some(m) = self.menu.as_mut() {
                    (m.x, m.y) = (lay2.surf_x, lay2.surf_y);
                }
            }
            self.paint_menu()?;
            self.request_frame();
        }
        Ok(true)
    }

    pub(in crate::app) fn super_menu_click(&mut self, x: f32, y: f32) -> Result<bool> {
        let Some(m) = self.menu.as_ref() else {
            return Ok(false);
        };
        let MenuKind::Super(ref st) = m.kind else {
            return Ok(false);
        };
        let lay = compute_layout(st);
        let (rx, ry) = (x - lay.surf_x, y - lay.surf_y);
        if let (Some(sub), Some((sx, sy, _, _))) = (st.sub.as_ref(), lay.sub) {
            if let Some(i) = popup_menu::hit(&sub.items, st.scale, rx - sx, ry - sy) {
                if let Some(tgt) = sub.targets.get(i).and_then(|t| t.clone()) {
                    return self.exec_super_target(tgt);
                }
            }
        }
        if let Some(i) = popup_menu::hit(&st.items, st.scale, rx - lay.main_ox, ry - lay.main_oy) {
            if let Some(tgt) = st.targets.get(i).and_then(|t| t.clone()) {
                return self.exec_super_target(tgt);
            }
            return Ok(true);
        }
        let in_main = rx >= lay.main_ox
            && rx < lay.main_ox + lay.main_w
            && ry >= lay.main_oy
            && ry < lay.main_oy + lay.main_h;
        let in_sub = lay
            .sub
            .is_some_and(|(sx, sy, sw, sh)| rx >= sx && rx < sx + sw && ry >= sy && ry < sy + sh);
        if !in_main && !in_sub {
            self.close_menu()?;
            self.request_frame();
        }
        Ok(true)
    }
}
