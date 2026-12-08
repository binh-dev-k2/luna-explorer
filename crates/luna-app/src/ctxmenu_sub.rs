//! Cascaded submenus for Luna's file context menu: model, layout, builder, and execution.

#[path = "ctxmenu_sub_ctl.rs"]
pub(in crate::app) mod ctl;
#[path = "ctxmenu_sub_exec.rs"]
mod exec;

use super::*;
use crate::ctxmenu::{self, Act, Entry};
use crate::i18n::ts;
use crate::popup_menu::{self, CustomEntry, CustomItem};
use luna_core::archive::ArchiveFormat;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum SubAct {
    Compress(ArchiveFormat),
    PinSidebar,
    ToggleFavorite,
    PinToPage(usize),
    ToggleTag(String),
    NewTag,
    Terminal(usize),
    TerminalAdmin,
    Tortoise(usize),
    ExtTool(&'static str),
}

#[derive(Clone, Debug)]
pub(super) struct FileSub {
    pub row_idx: usize,
    pub items: Vec<CustomEntry>,
    pub actions: Vec<Option<SubAct>>,
    pub hot: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CascadeLayout {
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

pub(super) fn compute_cascade(
    items: &[Entry],
    base_x: f32,
    base_y: f32,
    sub: Option<&FileSub>,
    win_w: f32,
    win_h: f32,
    s: f32,
) -> CascadeLayout {
    let (mw, mh) = ctxmenu::size(items, s);
    let Some(sub) = sub else {
        return CascadeLayout {
            surf_x: base_x,
            surf_y: base_y,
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
    let right_x = base_x + mw + gap;
    let sub_x = if right_x + sw <= win_w - 4.0 {
        right_x
    } else {
        (base_x - gap - sw).max(4.0)
    };
    let row_y = ctxmenu::rows(items, s)
        .get(sub.row_idx)
        .map_or(0.0, |&(top, _)| top);
    let sub_y = (base_y + row_y - 4.0 * s).clamp(4.0, (win_h - sh - 4.0).max(4.0));
    let x0 = base_x.min(sub_x);
    let y0 = base_y.min(sub_y);
    let x1 = (base_x + mw).max(sub_x + sw);
    let y1 = (base_y + mh).max(sub_y + sh);
    CascadeLayout {
        surf_x: x0,
        surf_y: y0,
        surf_w: x1 - x0,
        surf_h: y1 - y0,
        main_ox: base_x - x0,
        main_oy: base_y - y0,
        main_w: mw,
        main_h: mh,
        sub: Some((sub_x - x0, sub_y - y0, sw, sh)),
    }
}

fn push_sub(
    items: &mut Vec<CustomEntry>,
    actions: &mut Vec<Option<SubAct>>,
    id: &mut u32,
    item: CustomItem,
    act: SubAct,
) {
    items.push(Some(item));
    actions.push(Some(act));
    *id += 1;
}

impl App {
    pub(super) fn build_file_sub(&self, row_idx: usize, act: Act, names: &[String]) -> FileSub {
        let mut items = Vec::new();
        let mut actions = Vec::new();
        let mut id = 1u32;
        match act {
            Act::Compress => self.build_compress_sub(&mut items, &mut actions, &mut id),
            Act::AddToBookmarks => {
                self.build_bookmarks_sub(names, &mut items, &mut actions, &mut id)
            }
            Act::AddToTags => self.build_tags_sub(names, &mut items, &mut actions, &mut id),
            Act::Extensions => {
                for &ext in &luna_core::extensions::ALL_EXTS {
                    if !self.view2.ext.is_enabled(ext) {
                        continue;
                    }
                    let cur = id;
                    push_sub(
                        &mut items,
                        &mut actions,
                        &mut id,
                        CustomItem::action(cur, ts(ext.title()), ext.glyph()),
                        SubAct::ExtTool(ext.code()),
                    );
                }
                if !items.is_empty() {
                    items.push(None);
                    actions.push(None);
                }
                let cur = id;
                push_sub(
                    &mut items,
                    &mut actions,
                    &mut id,
                    CustomItem::action(cur, ts("Manage Extensions\u{2026}"), "\u{EA86}"),
                    SubAct::ExtTool("hub"),
                );
            }
            Act::Terminal => {
                for (i, p) in luna_core::terminal::discover_profiles().iter().enumerate() {
                    let cur = id;
                    push_sub(
                        &mut items,
                        &mut actions,
                        &mut id,
                        CustomItem::action(cur, p.name.clone(), "\u{E756}"),
                        SubAct::Terminal(i),
                    );
                }
                items.push(None);
                actions.push(None);
                let cur = id;
                push_sub(
                    &mut items,
                    &mut actions,
                    &mut id,
                    CustomItem::action(cur, ts("Open Terminal here as administrator"), "\u{E7EF}"),
                    SubAct::TerminalAdmin,
                );
            }
            Act::TortoiseGit => {
                for (i, cmd) in luna_core::tortoise_git::ALL_TORTOISE_CMDS
                    .iter()
                    .enumerate()
                {
                    let cur = id;
                    push_sub(
                        &mut items,
                        &mut actions,
                        &mut id,
                        CustomItem::action(cur, cmd.label(), "\u{E943}"),
                        SubAct::Tortoise(i),
                    );
                }
            }
            _ => {}
        }
        FileSub {
            row_idx,
            items,
            actions,
            hot: None,
        }
    }

    fn build_compress_sub(
        &self,
        items: &mut Vec<CustomEntry>,
        actions: &mut Vec<Option<SubAct>>,
        id: &mut u32,
    ) {
        let has_7z = luna_core::archive::detect_7z().is_some();
        let has_rar = luna_core::archive::detect_rar().is_some();
        push_sub(
            items,
            actions,
            id,
            CustomItem::action(*id, ts("To ZIP"), "\u{F012}"),
            SubAct::Compress(ArchiveFormat::Zip),
        );
        let l7z = if has_7z {
            "To 7z"
        } else {
            "To 7z (install 7-Zip)"
        };
        push_sub(
            items,
            actions,
            id,
            CustomItem::action(*id, ts(l7z), "\u{F012}").with_enabled(has_7z),
            SubAct::Compress(ArchiveFormat::SevenZ),
        );
        let lrar = if has_rar {
            "To RAR"
        } else {
            "To RAR (install WinRAR)"
        };
        push_sub(
            items,
            actions,
            id,
            CustomItem::action(*id, ts(lrar), "\u{F012}").with_enabled(has_rar),
            SubAct::Compress(ArchiveFormat::Rar),
        );
    }

    fn build_bookmarks_sub(
        &self,
        names: &[String],
        items: &mut Vec<CustomEntry>,
        actions: &mut Vec<Option<SubAct>>,
        id: &mut u32,
    ) {
        let fav_target = match names {
            [one] => path::join(&self.model.path, one),
            _ => self.model.path.clone(),
        };
        let fav_lbl = if self.is_favorited(&fav_target) {
            "Remove from Favorites"
        } else {
            "Add to Favorites"
        };
        push_sub(
            items,
            actions,
            id,
            CustomItem::action(*id, ts(fav_lbl), "\u{E734}"),
            SubAct::ToggleFavorite,
        );
        let single_folder = names.is_empty()
            || (names.len() == 1
                && self
                    .model
                    .entries
                    .iter()
                    .any(|e| e.name == names[0] && e.is_dir));
        if single_folder {
            let pin_t = match names {
                [one] => path::join(&self.model.path, one),
                _ => self.model.path.clone(),
            };
            let pinned = self
                .prefs
                .pins
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&pin_t));
            push_sub(
                items,
                actions,
                id,
                CustomItem::action(
                    *id,
                    ts(if pinned {
                        "Unpin from sidebar"
                    } else {
                        "Pin to sidebar"
                    }),
                    "\u{E718}",
                ),
                SubAct::PinSidebar,
            );
            if !self.view2.pages.pages.is_empty() {
                items.push(None);
                actions.push(None);
                for (i, pg) in self.view2.pages.pages.iter().enumerate() {
                    push_sub(
                        items,
                        actions,
                        id,
                        CustomItem::action(*id, pg.name.clone(), "\u{E718}"),
                        SubAct::PinToPage(i),
                    );
                }
            }
        }
    }

    fn build_tags_sub(
        &self,
        names: &[String],
        items: &mut Vec<CustomEntry>,
        actions: &mut Vec<Option<SubAct>>,
        id: &mut u32,
    ) {
        let targets = self.sub_target_paths(names);
        for def in self.view2.tags.store.defs() {
            let checked = !targets.is_empty()
                && targets
                    .iter()
                    .all(|p| self.view2.tags.store.has(p, &def.id));
            push_sub(
                items,
                actions,
                id,
                CustomItem::action(
                    *id,
                    crate::i18n::tr_owned(&def.name),
                    if checked { "\u{E73E}" } else { "\u{E8EC}" },
                ),
                SubAct::ToggleTag(def.id.clone()),
            );
        }
        if !items.is_empty() {
            items.push(None);
            actions.push(None);
        }
        push_sub(
            items,
            actions,
            id,
            CustomItem::action(*id, ts("New tag\u{2026}"), "\u{E710}"),
            SubAct::NewTag,
        );
    }

    pub(super) fn sub_target_paths(&self, names: &[String]) -> Vec<String> {
        if names.is_empty() {
            vec![self.model.path.clone()]
        } else {
            names
                .iter()
                .map(|n| path::join(&self.model.path, n))
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cascade_flips_left_near_window_edge() {
        let items = vec![Some(Act::Open), Some(Act::Compress)];
        let sub = FileSub {
            row_idx: 1,
            items: vec![Some(CustomItem::action(1, "To ZIP", "\u{F012}"))],
            actions: vec![Some(SubAct::Compress(ArchiveFormat::Zip))],
            hot: None,
        };
        let lay = compute_cascade(&items, 420.0, 60.0, Some(&sub), 680.0, 400.0, 1.0);
        let (sx, _, _, _) = lay.sub.expect("submenu layout");
        assert!(sx < lay.main_ox, "submenu flips left when right overflows");
    }
}
