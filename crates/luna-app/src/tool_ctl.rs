//! Shared coordinator for Extensions tool modals (`Batch Rename`, `Smart Extract`,
//! `Image Converter`, `Duplicate Finder`, `Extensions Hub`) and worker completion events.

#[path = "tool_click.rs"]
mod click;
#[path = "tool_jobs.rs"]
mod jobs;

use self::click::ToolClick;

use super::*;
use crate::textfield::Key;
use crate::tool_dup::{self, DupHit, DupTool};
use crate::tool_extract::{self, ExtractHit, ExtractTool};
use crate::tool_hub::{self, HubHit, HubTool};
use crate::tool_imgconv::{self, ImgConvHit, ImgConvTool};
use crate::tool_rename::{self, RenameHit, RenameTool};
use crate::tool_ui;
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

pub const WM_DUP_DONE: u32 = WM_APP + 34;

pub(super) enum ActiveTool {
    Rename(Box<RenameTool>),
    Extract(Box<ExtractTool>),
    ImgConv(Box<ImgConvTool>),
    Dup(Box<DupTool>),
    Hub(Box<HubTool>),
}

impl App {
    pub(super) fn tool_open(&self) -> bool {
        self.view2.active_tool.is_some()
    }

    pub(super) fn gather_tool_items(
        &self,
        names: &[String],
        exts: Option<&[&str]>,
    ) -> Vec<(String, bool)> {
        let mut out = Vec::new();
        let src_names: Vec<String> = if !names.is_empty() {
            names.to_vec()
        } else {
            self.selected_names()
        };
        for n in &src_names {
            if let Some(e) = self.model.entries.iter().find(|e| &e.name == n) {
                let p = path::join(&self.model.path, &e.name);
                if let Some(filter) = exts {
                    if !e.is_dir && filter.iter().any(|x| e.ext().eq_ignore_ascii_case(x)) {
                        out.push((p, false));
                    }
                } else {
                    out.push((p, e.is_dir));
                }
            }
        }
        if out.is_empty() {
            for e in &self.model.entries {
                if let Some(filter) = exts {
                    if !e.is_dir && filter.iter().any(|x| e.ext().eq_ignore_ascii_case(x)) {
                        out.push((path::join(&self.model.path, &e.name), false));
                    }
                } else {
                    out.push((path::join(&self.model.path, &e.name), e.is_dir));
                }
            }
        }
        out
    }

    fn gather_images(&self, names: &[String]) -> Vec<String> {
        self.gather_tool_items(names, None)
            .into_iter()
            .filter(|(p, is_dir)| {
                !*is_dir
                    && std::path::Path::new(p)
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(luna_core::img_convert::is_convertible_ext)
            })
            .map(|(p, _)| p)
            .collect()
    }

    pub(super) fn open_ext_tool(&mut self, id: &str, names: &[String]) -> Result<()> {
        if self.is_home() && id != "hub" {
            return Ok(());
        }
        let _ = self.dismiss_menu();
        let _ = self.dismiss_filter_popup();
        let _ = self.dismiss_tag_popup();
        self.end_edit()?;
        match id {
            "batch_rename" => {
                let items = self.gather_tool_items(names, None);
                self.view2.active_tool = Some(ActiveTool::Rename(Box::new(RenameTool::new(items))));
            }
            "smart_extract" => {
                let archs: Vec<String> = self
                    .gather_tool_items(names, Some(&["zip", "7z", "rar", "tar", "gz", "tgz"]))
                    .into_iter()
                    .map(|(p, _)| p)
                    .collect();
                self.view2.active_tool =
                    Some(ActiveTool::Extract(Box::new(ExtractTool::new(archs))));
            }
            "image_converter" => {
                let imgs = self.gather_images(names);
                self.view2.active_tool =
                    Some(ActiveTool::ImgConv(Box::new(ImgConvTool::new(imgs))));
            }
            "duplicate_finder" => {
                let roots: Vec<String> = self
                    .gather_tool_items(names, None)
                    .into_iter()
                    .filter(|(_, is_dir)| *is_dir)
                    .map(|(p, _)| p)
                    .collect();
                let target = if roots.is_empty() {
                    vec![self.model.path.clone()]
                } else {
                    roots
                };
                self.view2.active_tool = Some(ActiveTool::Dup(Box::new(DupTool::new(target))));
            }
            "hub" => {
                self.view2.active_tool = Some(ActiveTool::Hub(Box::default()));
            }
            _ => return Ok(()),
        }
        self.dirty_chrome = true;
        self.request_frame_ok()
    }

    pub(super) fn paint_tool_overlay(&self) -> Result<bool> {
        let Some(tool) = &self.view2.active_tool else {
            return Ok(false);
        };
        let s = self.scene.scale;
        match tool {
            ActiveTool::Rename(st) => {
                let avail = [
                    220.0 * s,
                    220.0 * s,
                    100.0 * s,
                    100.0 * s,
                    220.0 * s,
                    72.0 * s,
                ];
                let views =
                    tool_ui::make_views(&st.fields, &avail, &self.gpu.dwrite, &self.fonts.body);
                let st_copy = RenameTool {
                    items: st.items.clone(),
                    rule: st.rule.clone(),
                    fields: st.fields.clone(),
                    focused: st.focused,
                    rows: st.rows.clone(),
                    scroll: st.scroll,
                    hover: st.hover,
                };
                let paint = move |p: &mut luna_ui::Painter, w: f32, h: f32| {
                    tool_rename::paint(p, w, h, &st_copy, &views);
                };
                self.scene
                    .paint_overlay(&self.gpu, &self.fonts, Some(&paint))?;
            }
            ActiveTool::Extract(st) => {
                let views = tool_ui::make_views(
                    &st.fields,
                    &[290.0 * s, 290.0 * s],
                    &self.gpu.dwrite,
                    &self.fonts.body,
                );
                let st_copy = st.as_ref().clone();
                let paint = move |p: &mut luna_ui::Painter, w: f32, h: f32| {
                    tool_extract::paint(p, w, h, &st_copy, &views);
                };
                self.scene
                    .paint_overlay(&self.gpu, &self.fonts, Some(&paint))?;
            }
            ActiveTool::ImgConv(st) => {
                let views = tool_ui::make_views(
                    std::slice::from_ref(&st.out_field),
                    &[290.0 * s],
                    &self.gpu.dwrite,
                    &self.fonts.body,
                );
                let st_copy = st.as_ref().clone();
                let paint = move |p: &mut luna_ui::Painter, w: f32, h: f32| {
                    tool_imgconv::paint(p, w, h, &st_copy, views.first());
                };
                self.scene
                    .paint_overlay(&self.gpu, &self.fonts, Some(&paint))?;
            }
            ActiveTool::Dup(st) => {
                let views = tool_ui::make_views(
                    std::slice::from_ref(&st.min_kb_field),
                    &[52.0 * s],
                    &self.gpu.dwrite,
                    &self.fonts.body,
                );
                let st_copy = st.as_ref().clone();
                let paint = move |p: &mut luna_ui::Painter, w: f32, h: f32| {
                    tool_dup::paint(p, w, h, &st_copy, views.first());
                };
                self.scene
                    .paint_overlay(&self.gpu, &self.fonts, Some(&paint))?;
            }
            ActiveTool::Hub(st) => {
                let st_copy = st.as_ref().clone();
                let reg = self.view2.ext.clone();
                let paint = move |p: &mut luna_ui::Painter, w: f32, h: f32| {
                    tool_hub::paint(p, w, h, &st_copy, &reg);
                };
                self.scene
                    .paint_overlay(&self.gpu, &self.fonts, Some(&paint))?;
            }
        }
        Ok(true)
    }

    pub(super) fn tool_hover(&mut self, x: f32, y: f32) -> Result<()> {
        let (w, h, s) = (
            self.scene.width as f32,
            self.scene.height as f32,
            self.scene.scale,
        );
        let reg = &self.view2.ext;
        let changed = match self.view2.active_tool.as_mut() {
            Some(ActiveTool::Rename(st)) => {
                let n = tool_rename::hit_test(st, w, h, s, x, y);
                let c = n != st.hover;
                st.hover = n;
                c
            }
            Some(ActiveTool::Extract(st)) => {
                let n = tool_extract::hit_test(st, w, h, s, x, y);
                let c = n != st.hover;
                st.hover = n;
                c
            }
            Some(ActiveTool::ImgConv(st)) => {
                let n = tool_imgconv::hit_test(st, w, h, s, x, y);
                let c = n != st.hover;
                st.hover = n;
                c
            }
            Some(ActiveTool::Dup(st)) => {
                let n = tool_dup::hit_test(st, w, h, s, x, y);
                let c = n != st.hover;
                st.hover = n;
                c
            }
            Some(ActiveTool::Hub(st)) => {
                let n = tool_hub::hit_test(w, h, s, x, y, reg);
                let c = n != st.hover;
                st.hover = n;
                c
            }
            None => return Ok(()),
        };
        if changed {
            self.dirty_chrome = true;
            self.request_frame();
        }
        Ok(())
    }

    pub(super) fn tool_wheel(&mut self, x: f32, y: f32, delta: i16) -> Result<bool> {
        let (w, h, s) = (
            self.scene.width as f32,
            self.scene.height as f32,
            self.scene.scale,
        );
        let handled = match self.view2.active_tool.as_mut() {
            Some(ActiveTool::Rename(st)) => tool_rename::wheel(st, w, h, s, x, y, delta),
            Some(ActiveTool::Extract(st)) => tool_extract::wheel(st, w, h, s, x, y, delta),
            Some(ActiveTool::ImgConv(st)) => tool_imgconv::wheel(st, w, h, s, x, y, delta),
            Some(ActiveTool::Dup(st)) => tool_dup::wheel(st, w, h, s, x, y, delta),
            Some(ActiveTool::Hub(_)) | None => return Ok(false),
        };
        if handled {
            self.dirty_chrome = true;
            self.request_frame();
        }
        Ok(true)
    }

    pub(super) fn tool_click(&mut self, x: f32, y: f32) -> Result<()> {
        let (w, h, s) = (
            self.scene.width as f32,
            self.scene.height as f32,
            self.scene.scale,
        );
        let hit = match self.view2.active_tool.as_ref() {
            Some(ActiveTool::Rename(st)) => {
                tool_rename::hit_test(st, w, h, s, x, y).map(ToolClick::Rename)
            }
            Some(ActiveTool::Extract(st)) => {
                tool_extract::hit_test(st, w, h, s, x, y).map(ToolClick::Extract)
            }
            Some(ActiveTool::ImgConv(st)) => {
                tool_imgconv::hit_test(st, w, h, s, x, y).map(ToolClick::ImgConv)
            }
            Some(ActiveTool::Dup(st)) => tool_dup::hit_test(st, w, h, s, x, y).map(ToolClick::Dup),
            Some(ActiveTool::Hub(_)) => {
                tool_hub::hit_test(w, h, s, x, y, &self.view2.ext).map(ToolClick::Hub)
            }
            None => None,
        };
        if let Some(c) = hit {
            self.dispatch_tool_click(c)?;
            self.dirty_chrome = true;
            self.request_frame();
        }
        Ok(())
    }

    pub(super) fn tool_key(&mut self, vk: VIRTUAL_KEY, ctrl: bool) -> Option<Result<bool>> {
        self.view2.active_tool.as_ref()?;
        if vk == VK_ESCAPE {
            self.view2.active_tool = None;
            self.dirty_chrome = true;
            return Some(self.request_frame_ok().map(|()| true));
        }
        if let Some(k) = tool_ui::map_vk(vk, ctrl) {
            match self.view2.active_tool.as_mut() {
                Some(ActiveTool::Rename(st)) => {
                    if k == Key::Tab {
                        st.focused = (st.focused + 1) % st.fields.len();
                    } else if k == Key::Enter && st.valid_change_count() > 0 && !st.has_errors() {
                        self.run_batch_rename();
                    } else {
                        st.fields[st.focused].key(k, ctrl, false, || None, |_| {});
                        st.sync_preview();
                    }
                }
                Some(ActiveTool::Extract(st)) => {
                    if k == Key::Tab {
                        st.focused = (st.focused + 1) % st.fields.len();
                    } else {
                        st.fields[st.focused].key(k, ctrl, false, || None, |_| {});
                        st.sync_cfg();
                    }
                }
                Some(ActiveTool::ImgConv(st)) => {
                    st.out_field.key(k, ctrl, false, || None, |_| {});
                    st.sync_opt();
                }
                Some(ActiveTool::Dup(st)) => {
                    st.min_kb_field.key(k, ctrl, false, || None, |_| {});
                    st.sync_min_kb();
                }
                Some(ActiveTool::Hub(_)) | None => {}
            }
            self.dirty_chrome = true;
            self.request_frame();
        }
        Some(Ok(true))
    }

    pub(super) fn tool_char(&mut self, ch: char) -> bool {
        if !self.tool_open() {
            return false;
        }
        if !ch.is_control() {
            match self.view2.active_tool.as_mut() {
                Some(ActiveTool::Rename(st)) => {
                    if st.focused == 5 && !ch.is_ascii_digit() {
                        return true;
                    }
                    st.fields[st.focused].insert(ch.encode_utf8(&mut [0; 4]));
                    st.sync_preview();
                }
                Some(ActiveTool::Extract(st)) => {
                    st.fields[st.focused].insert(ch.encode_utf8(&mut [0; 4]));
                    st.sync_cfg();
                }
                Some(ActiveTool::ImgConv(st)) => {
                    st.out_field.insert(ch.encode_utf8(&mut [0; 4]));
                    st.sync_opt();
                }
                Some(ActiveTool::Dup(st)) => {
                    if !ch.is_ascii_digit() {
                        return true;
                    }
                    st.min_kb_field.insert(ch.encode_utf8(&mut [0; 4]));
                    st.sync_min_kb();
                }
                Some(ActiveTool::Hub(_)) | None => return true,
            }
            self.dirty_chrome = true;
            self.request_frame();
        }
        true
    }
}
