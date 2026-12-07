//! Builds [`UiaSnapshot`] from `App` layout/model state in screen physical pixels.

use super::state::{
    client_origin, client_to_screen_rect, clip_rect, BtnId, BtnSnap, EditId, EditSnap, FocusTarget,
    ItemSnap, UiaSnapshot,
};
use crate::actionbar::{self, Action};
use crate::app::App;
use crate::group_view::VRow;
use crate::home::HOME;
use crate::i18n::ts;
use crate::layout::{
    address_bar_x, button_x, help_button_x, row_height_px, search_box_x, theme_button_x,
    toolbar_pad_dip, Button, View, ACTIONBAR_DIP, BUTTONS,
};
use luna_core::path;

fn toolbar_meta(b: Button) -> (&'static str, &'static str) {
    match b {
        Button::Back => ("Back", "ToolbarBack"),
        Button::Forward => ("Forward", "ToolbarForward"),
        Button::Up => ("Up", "ToolbarUp"),
        Button::Refresh => ("Refresh", "ToolbarRefresh"),
        Button::Help => ("Keyboard shortcuts", "ToolbarHelp"),
        Button::Settings => ("Settings", "ToolbarSettings"),
    }
}

fn action_auto_id(a: Action) -> &'static str {
    match a {
        Action::Cut => "ActionCut",
        Action::Copy => "ActionCopy",
        Action::Paste => "ActionPaste",
        Action::Rename => "ActionRename",
        Action::Delete => "ActionDelete",
        Action::Share => "ActionShare",
        Action::Tag => "ActionTag",
    }
}

impl App {
    pub(super) fn build_uia_snapshot(&self, folder_gen: u64) -> UiaSnapshot {
        let origin = client_origin(self.hwnd);
        let (w, h, s) = (
            self.scene.width as f32,
            self.scene.height as f32,
            self.scene.scale,
        );
        let tabs_h = self.scene.tabs_h() as f32;
        let tb_h = self.scene.toolbar_h() as f32;
        let pad = toolbar_pad_dip(crate::display::opts().density) * s;
        let (bt, bb) = (tabs_h + pad, tb_h - pad);

        let buttons = self.uia_buttons(origin, w, s, bt, bb, tb_h);
        let addr_focused = self.edit.address_view().is_some();
        let edits = self.uia_edits(origin, w, s, bt, bb, addr_focused);

        let list_visible = !self.is_home();
        let list_x = self.scene.list_x() as f32;
        let list_w = self.scene.list_w() as f32;
        let list_top = self.scene.list_top() as f32;
        let list_bottom = (h - self.scene.status_h() as f32).max(list_top);
        let bounds = (list_x, list_top, list_x + list_w, list_bottom);
        let list_has_focus = list_visible && !addr_focused && !self.search_active;
        let items = if list_visible {
            self.visible_uia_items(origin, bounds, list_has_focus)
        } else {
            Vec::new()
        };
        let focus = if addr_focused {
            FocusTarget::Address
        } else if self.search_active {
            FocusTarget::Search
        } else if let Some(it) = items.iter().find(|it| it.focused) {
            FocusTarget::ListItem {
                gen_id: folder_gen,
                entry: it.entry,
            }
        } else if list_visible {
            FocusTarget::List
        } else {
            FocusTarget::Window
        };

        UiaSnapshot {
            folder_gen,
            window_name: self.uia_window_name(),
            window_rect: client_to_screen_rect(origin, 0.0, 0.0, w, h),
            buttons,
            edits,
            list_name: ts("File list").to_owned(),
            list_rect: client_to_screen_rect(origin, bounds.0, bounds.1, bounds.2, bounds.3),
            list_visible,
            items,
            focus,
        }
    }

    fn uia_window_name(&self) -> String {
        let folder = if self.is_home() {
            ts("Home").to_owned()
        } else if self.is_recycle() {
            ts("Recycle Bin").to_owned()
        } else if let Some(tag_id) = self.model.path.strip_prefix(luna_core::tags::TAG_PREFIX) {
            self.view2
                .tags
                .tag_display_name(tag_id)
                .unwrap_or_else(|| ts("Tags").to_owned())
        } else {
            path::segments(&self.model.path)
                .into_iter()
                .last()
                .map_or_else(|| path::display(&self.model.path), |(l, _)| l)
        };
        window_title_for(&folder)
    }

    fn uia_buttons(
        &self,
        origin: (f64, f64),
        w: f32,
        s: f32,
        bt: f32,
        bb: f32,
        tb_h: f32,
    ) -> Vec<BtnSnap> {
        let nav_enabled = [
            self.history.can_back(),
            self.history.can_forward(),
            self.model.path != HOME,
            true,
        ];
        let mut buttons = Vec::with_capacity(13);
        for (&b, &enabled) in BUTTONS.iter().zip(&nav_enabled) {
            let i = buttons.len();
            let (l, r) = button_x(i, s);
            let (label, auto_id) = toolbar_meta(b);
            buttons.push(BtnSnap {
                id: BtnId::Toolbar(b),
                name: ts(label).to_owned(),
                auto_id,
                rect: client_to_screen_rect(origin, l, bt, r, bb),
                enabled,
            });
        }
        for (b, (l, r)) in [
            (Button::Help, help_button_x(w, s)),
            (Button::Settings, theme_button_x(w, s)),
        ] {
            let (label, auto_id) = toolbar_meta(b);
            buttons.push(BtnSnap {
                id: BtnId::Toolbar(b),
                name: ts(label).to_owned(),
                auto_id,
                rect: client_to_screen_rect(origin, l, bt, r, bb),
                enabled: true,
            });
        }
        let list_x = self.scene.list_x() as f32;
        let list_w = self.scene.list_w() as f32;
        let ab = self.actionbar_state();
        if ab.visible {
            let ab_b = tb_h + (ACTIONBAR_DIP * s).round();
            for (act, x0, x1) in actionbar::layout(list_w, s) {
                if x0 >= list_w - 8.0 * s {
                    break;
                }
                buttons.push(BtnSnap {
                    id: BtnId::Action(act),
                    name: ts(act.label()).to_owned(),
                    auto_id: action_auto_id(act),
                    rect: client_to_screen_rect(
                        origin,
                        list_x + x0,
                        tb_h + 3.0 * s,
                        list_x + x1.min(list_w - 6.0 * s),
                        ab_b - 4.0 * s,
                    ),
                    enabled: ab.enabled.get(act.idx()).copied().unwrap_or(false),
                });
            }
        }
        buttons
    }

    fn uia_edits(
        &self,
        origin: (f64, f64),
        w: f32,
        s: f32,
        bt: f32,
        bb: f32,
        addr_focused: bool,
    ) -> [EditSnap; 2] {
        let addr_val = self
            .edit
            .address_text()
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if self.is_home() {
                    ts("Home").to_owned()
                } else if self.is_recycle() {
                    ts("Recycle Bin").to_owned()
                } else {
                    path::display(&self.model.path)
                }
            });
        let (al, ar) = address_bar_x(w, s);
        let (sl, sr) = search_box_x(w, s);
        let search_val = self
            .model
            .searching
            .as_deref()
            .unwrap_or(self.model.filter())
            .to_owned();
        [
            EditSnap {
                id: EditId::Address,
                name: ts("Address").to_owned(),
                auto_id: "AddressEdit",
                value: addr_val,
                rect: client_to_screen_rect(origin, al, bt, ar, bb),
                focused: addr_focused,
            },
            EditSnap {
                id: EditId::Search,
                name: ts("Search").to_owned(),
                auto_id: "SearchEdit",
                value: search_val,
                rect: client_to_screen_rect(origin, sl, bt, sr, bb),
                focused: self.search_active,
            },
        ]
    }

    fn visible_uia_items(
        &self,
        origin: (f64, f64),
        bounds: (f32, f32, f32, f32),
        list_has_focus: bool,
    ) -> Vec<ItemSnap> {
        let mut out = Vec::new();
        let (lx, lt, lr, lb) = bounds;
        if lr <= lx || lb <= lt {
            return out;
        }
        if self.is_columns_view() {
            return self.visible_miller_uia_items(origin, bounds, list_has_focus);
        }
        let grid = self.grid();
        let push_entry = |out: &mut Vec<ItemSnap>, idx: usize, raw: (f32, f32, f32, f32)| {
            let Some((cl, ct, cr, cb)) = clip_rect(raw, bounds) else {
                return;
            };
            let name = if self.is_recycle() {
                self.recycle
                    .visible
                    .get(idx)
                    .map(|r| r.name.clone())
                    .or_else(|| self.model.entries.get(idx).map(|e| e.name.clone()))
            } else {
                self.model
                    .entries
                    .get(idx)
                    .map(|e| crate::display::shown_name(&e.name, e.is_dir).to_owned())
            };
            let Some(name) = name else { return };
            out.push(ItemSnap {
                entry: idx,
                name,
                rect: client_to_screen_rect(origin, cl, ct, cr, cb),
                selected: self.sel.contains(idx),
                focused: list_has_focus && self.sel.focus == Some(idx),
            });
        };

        let (rh, off) = (self.vp.row_h, self.vp.offset);
        if let Some(gl) = self.active_groups() {
            for vr in self.vp.visible_rows() {
                let top = lt + vr as f32 * rh - off;
                match gl.rows.get(vr) {
                    Some(VRow::Item(idx)) => push_entry(&mut out, *idx, (lx, top, lr, top + rh)),
                    Some(VRow::GridRow(indices)) => {
                        for (c, &idx) in indices.iter().enumerate() {
                            let x0 = lx + grid.left + c as f32 * grid.tile_w;
                            push_entry(&mut out, idx, (x0, top, x0 + grid.tile_w, top + rh));
                        }
                    }
                    _ => {}
                }
            }
        } else if self.is_recycle() || self.view == View::Details {
            for row in self.vp.visible_rows() {
                let top = lt + row as f32 * rh - off;
                push_entry(&mut out, row, (lx, top, lr, top + rh));
            }
        } else {
            let n = self.model.entries.len();
            for row in self.vp.visible_rows() {
                let top = lt + row as f32 * rh - off;
                for c in 0..grid.cols {
                    let idx = row * grid.cols + c;
                    if idx >= n {
                        break;
                    }
                    let x0 = lx + grid.left + c as f32 * grid.tile_w;
                    push_entry(&mut out, idx, (x0, top, x0 + grid.tile_w, top + rh));
                }
            }
        }
        out
    }

    fn visible_miller_uia_items(
        &self,
        origin: (f64, f64),
        bounds: (f32, f32, f32, f32),
        list_has_focus: bool,
    ) -> Vec<ItemSnap> {
        let mut out = Vec::new();
        let (lx, lt, _, lb) = bounds;
        let m = &self.view2.miller;
        let Some(col) = m.cols.get(m.active) else {
            return out;
        };
        let s = self.scene.scale;
        let col_w = crate::miller::col_width(m.cols.len(), bounds.2 - lx, s, m.show_preview);
        let row_h = row_height_px(crate::display::opts().density, s);
        let cx0 = lx + m.active as f32 * col_w - m.h_scroll;
        let first = (col.scroll / row_h).floor().max(0.0) as usize;
        let last = ((col.scroll + (lb - lt)) / row_h).ceil().max(0.0) as usize;
        for i in first..last.min(col.model.entries.len()) {
            let Some(e) = col.model.entries.get(i) else {
                continue;
            };
            let top = lt + i as f32 * row_h - col.scroll;
            let Some((cl, ct, cr, cb)) = clip_rect((cx0, top, cx0 + col_w, top + row_h), bounds)
            else {
                continue;
            };
            let selected = col.selected == Some(i);
            out.push(ItemSnap {
                entry: i,
                name: crate::display::shown_name(&e.name, e.is_dir).to_owned(),
                rect: client_to_screen_rect(origin, cl, ct, cr, cb),
                selected,
                focused: list_has_focus && selected,
            });
        }
        out
    }
}

pub(super) fn window_title_for(folder: &str) -> String {
    if folder.is_empty() {
        "Luna Explorer".to_owned()
    } else {
        format!("{folder} \u{2013} Luna Explorer")
    }
}
