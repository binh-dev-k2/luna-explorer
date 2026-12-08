//! Painting and pointer/keyboard routing for cascaded submenus inside `MenuKind::Files`.

use super::{compute_cascade, FileSub};
use crate::app::ctxmenu_ctl::{MenuKind, MenuState};
use crate::app::*;
use crate::ctxmenu;
use crate::popup_menu;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
};

impl App {
    pub(in crate::app) fn paint_files_menu(&self) -> Result<()> {
        let Some(m) = &self.menu else {
            return Ok(());
        };
        let MenuKind::Files {
            items,
            base_x,
            base_y,
            sub,
            ..
        } = &m.kind
        else {
            return Ok(());
        };
        let lay = compute_cascade(
            items,
            *base_x,
            *base_y,
            sub.as_deref(),
            self.scene.width as f32,
            self.scene.height as f32,
            self.scene.scale,
        );
        let items = items.clone();
        let sub = sub.clone();
        let hot = m.hot;
        let paint = move |p: &mut luna_ui::Painter, _w: f32, _h: f32| {
            ctxmenu::paint_panel(
                p,
                &items,
                hot,
                lay.main_ox,
                lay.main_oy,
                lay.main_w,
                lay.main_h,
            );
            if let (Some(sub), Some((sx, sy, sw, sh))) = (sub.as_ref(), lay.sub) {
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

    pub(in crate::app) fn files_menu_hover(&mut self, x: f32, y: f32) -> Result<bool> {
        let s = self.scene.scale;
        let (ww, wh) = (self.scene.width as f32, self.scene.height as f32);
        let (sub_sh, main_hit, sub_act, keep_open, sub_was_hot, cur_sub_row, cur_hot, names_c) = {
            let Some(m) = self.menu.as_ref() else {
                return Ok(false);
            };
            let MenuKind::Files {
                items,
                names,
                base_x,
                base_y,
                sub,
                ..
            } = &m.kind
            else {
                return Ok(false);
            };
            let lay = compute_cascade(items, *base_x, *base_y, sub.as_deref(), ww, wh, s);
            let (rx, ry) = (x - lay.surf_x, y - lay.surf_y);
            let sub_sh = sub
                .as_deref()
                .zip(lay.sub)
                .and_then(|(sb, (sx, sy, _, _))| popup_menu::hit(&sb.items, s, rx - sx, ry - sy));
            let row_y = sub
                .as_deref()
                .and_then(|sb| ctxmenu::rows(items, s).get(sb.row_idx).copied())
                .unwrap_or((0.0, 0.0));
            let keep = lay.sub.is_some_and(|sub_r| {
                crate::app::menu_corridor::should_keep_cascade_sub(
                    (x, y),
                    m.hover_pt,
                    crate::app::menu_corridor::CascadeRects {
                        surf_x: lay.surf_x,
                        surf_y: lay.surf_y,
                        main_local: (lay.main_ox, lay.main_oy, lay.main_w, lay.main_h),
                        sub_local: sub_r,
                        row_y_local: row_y,
                    },
                )
            });
            let main_hit = ctxmenu::hit(items, s, rx - lay.main_ox, ry - lay.main_oy);
            let sub_act = main_hit.and_then(|i| items[i].filter(|a| a.has_sub()).map(|a| (i, a)));
            (
                sub_sh,
                main_hit,
                sub_act,
                keep,
                sub.as_deref().is_some_and(|sb| sb.hot.is_some()),
                sub.as_deref().map(|sb| sb.row_idx),
                m.hot,
                names.clone(),
            )
        };
        if let Some(m) = self.menu.as_mut() {
            m.hover_pt = Some((x, y));
        }
        if let Some(sh) = sub_sh {
            let changed = cur_sub_row
                .and_then(|row| {
                    if let Some(MenuState {
                        kind: MenuKind::Files { sub: Some(sb), .. },
                        hot,
                        ..
                    }) = self.menu.as_mut()
                    {
                        if sb.hot != Some(sh) || *hot != Some(row) {
                            sb.hot = Some(sh);
                            *hot = Some(row);
                            return Some(true);
                        }
                    }
                    None
                })
                .unwrap_or(false);
            if changed {
                self.paint_menu()?;
                self.request_frame();
            }
            return Ok(true);
        }
        if keep_open && sub_act.map(|(i, _)| i) != cur_sub_row {
            if sub_was_hot {
                if let Some(MenuState {
                    kind: MenuKind::Files { sub: Some(sb), .. },
                    ..
                }) = self.menu.as_mut()
                {
                    sb.hot = None;
                }
                self.paint_menu()?;
                self.request_frame();
            }
            return Ok(true);
        }
        let need_sub = match (sub_act, cur_sub_row) {
            (Some((i, _)), Some(cur)) => cur != i,
            (Some(_), None) | (None, Some(_)) => true,
            (None, None) => false,
        };
        if need_sub || cur_hot != main_hit || sub_was_hot {
            let built: Option<Box<FileSub>> =
                sub_act.map(|(i, a)| Box::new(self.build_file_sub(i, a, &names_c)));
            if let Some(MenuState {
                kind: MenuKind::Files { sub, .. },
                hot,
                ..
            }) = self.menu.as_mut()
            {
                *hot = main_hit;
                *sub = built;
            }
            self.paint_menu()?;
            self.request_frame();
        }
        Ok(true)
    }

    pub(in crate::app) fn files_menu_click(&mut self, x: f32, y: f32) -> Result<bool> {
        let s = self.scene.scale;
        let (ww, wh) = (self.scene.width as f32, self.scene.height as f32);
        let (sub_pick, main_pick, inside_any, names) = {
            let Some(m) = self.menu.as_ref() else {
                return Ok(false);
            };
            let MenuKind::Files {
                items,
                names,
                base_x,
                base_y,
                sub,
                ..
            } = &m.kind
            else {
                return Ok(false);
            };
            let lay = compute_cascade(items, *base_x, *base_y, sub.as_deref(), ww, wh, s);
            let (rx, ry) = (x - lay.surf_x, y - lay.surf_y);
            let sub_pick = sub
                .as_deref()
                .zip(lay.sub)
                .and_then(|(sb, (sx, sy, _, _))| {
                    popup_menu::hit(&sb.items, s, rx - sx, ry - sy)
                        .and_then(|i| sb.actions.get(i).and_then(|a| a.clone()))
                });
            let main_pick = ctxmenu::hit(items, s, rx - lay.main_ox, ry - lay.main_oy);
            let in_main = rx >= lay.main_ox
                && rx < lay.main_ox + lay.main_w
                && ry >= lay.main_oy
                && ry < lay.main_oy + lay.main_h;
            let in_sub = lay.sub.is_some_and(|(sx, sy, sw, sh)| {
                rx >= sx && rx < sx + sw && ry >= sy && ry < sy + sh
            });
            (sub_pick, main_pick, in_main || in_sub, names.clone())
        };
        if let Some(act) = sub_pick {
            self.close_menu()?;
            return self.exec_file_sub(&act, &names).map(|()| true);
        }
        if let Some(i) = main_pick {
            let sub_parent = self.menu.as_ref().and_then(|m| match &m.kind {
                MenuKind::Files { items, .. } => items[i].filter(|a| a.has_sub()),
                _ => None,
            });
            if let Some(a) = sub_parent {
                let mut sb = Box::new(self.build_file_sub(i, a, &names));
                sb.hot = popup_menu::step(&sb.items, None, true);
                if let Some(MenuState {
                    kind: MenuKind::Files { sub, .. },
                    hot,
                    ..
                }) = self.menu.as_mut()
                {
                    *hot = Some(i);
                    *sub = Some(sb);
                }
                self.paint_menu()?;
                return self.request_frame_ok().map(|()| true);
            }
            self.run_menu_entry(i)?;
            return Ok(true);
        }
        if !inside_any {
            self.close_menu()?;
            self.request_frame();
        }
        Ok(true)
    }

    pub(in crate::app) fn files_menu_key(&mut self, vk: VIRTUAL_KEY) -> Result<bool> {
        match vk {
            VK_ESCAPE => {
                self.close_menu()?;
                self.request_frame();
            }
            VK_LEFT => {
                if let Some(MenuState {
                    kind: MenuKind::Files { sub, .. },
                    hot,
                    ..
                }) = self.menu.as_mut()
                {
                    if let Some(sb) = sub.take() {
                        *hot = Some(sb.row_idx);
                    }
                }
                self.paint_menu()?;
                self.request_frame();
            }
            VK_RIGHT => {
                let open = self.menu.as_ref().and_then(|m| match &m.kind {
                    MenuKind::Files { items, names, .. } => m.hot.and_then(|i| {
                        items[i]
                            .filter(|a| a.has_sub())
                            .map(|a| (i, a, names.clone()))
                    }),
                    _ => None,
                });
                if let Some((i, a, names)) = open {
                    let mut sb = Box::new(self.build_file_sub(i, a, &names));
                    sb.hot = popup_menu::step(&sb.items, None, true);
                    if let Some(MenuState {
                        kind: MenuKind::Files { sub, .. },
                        ..
                    }) = self.menu.as_mut()
                    {
                        *sub = Some(sb);
                    }
                    self.paint_menu()?;
                    self.request_frame();
                }
            }
            VK_UP | VK_DOWN => {
                let down = vk == VK_DOWN;
                if let Some(MenuState {
                    kind: MenuKind::Files { items, sub, .. },
                    hot,
                    ..
                }) = self.menu.as_mut()
                {
                    if let Some(sb) = sub.as_mut().filter(|s| s.hot.is_some()) {
                        sb.hot = popup_menu::step(&sb.items, sb.hot, down);
                    } else {
                        *hot = ctxmenu::step(items, *hot, down);
                        *sub = None;
                    }
                }
                self.paint_menu()?;
                self.request_frame();
            }
            VK_RETURN | VK_SPACE => {
                let target = self.menu.as_ref().and_then(|m| match &m.kind {
                    MenuKind::Files { sub, names, .. } => sub
                        .as_ref()
                        .filter(|sb| sb.hot.is_some())
                        .and_then(|sb| {
                            sb.hot
                                .and_then(|i| sb.actions.get(i))
                                .and_then(|a| a.clone())
                        })
                        .map(|act| (act, names.clone())),
                    _ => None,
                });
                if let Some((act, names)) = target {
                    self.close_menu()?;
                    self.exec_file_sub(&act, &names)?;
                } else if let Some(i) = self.menu.as_ref().and_then(|m| m.hot) {
                    self.run_menu_entry(i)?;
                }
            }
            _ => {}
        }
        Ok(true)
    }
}
