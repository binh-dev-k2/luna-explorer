//! Controller for the faceted Filter (Category / Type) popover.

use super::*;
use crate::filter_ui::{self, FilterHit, FilterPopup, FilterRow, FilterTab};
use luna_core::file_category::FilterSpec;

impl App {
    pub(super) fn toggle_filter_popup(&mut self) -> Result<()> {
        if self.is_home() {
            return Ok(());
        }
        if self.view2.filter.take().is_some() {
            self.dirty_header = true;
            return self
                .paint_filter_popup()
                .and_then(|()| self.request_frame_ok());
        }
        let _ = self.dismiss_menu();
        let _ = self.dismiss_tag_popup();
        self.end_edit()?;
        let s = self.scene.scale;
        let list_w = self.scene.list_w() as f32;
        let list_x = self.scene.list_x() as f32;
        let (_, rx1) = crate::actionbar::filter_rect(list_w, s)
            .unwrap_or((list_w - 110.0 * s, list_w - 14.0 * s));
        let pop_w = filter_ui::POPUP_W_DIP * s;
        let x = (list_x + rx1 - pop_w).clamp(
            8.0 * s,
            (self.scene.width as f32 - pop_w - 8.0 * s).max(8.0 * s),
        );
        let y =
            (self.scene.content_top() as f32 + crate::layout::ACTIONBAR_DIP * s + 2.0 * s).round();
        self.view2.filter = Some(FilterPopup {
            x,
            y,
            tab: FilterTab::Category,
            scroll: 0.0,
            hover: None,
            saved_flash: false,
        });
        self.dirty_header = true;
        self.paint_filter_popup()?;
        self.request_frame_ok()
    }

    pub(super) fn dismiss_filter_popup(&mut self) -> Result<()> {
        if self.view2.filter.take().is_some() {
            self.dirty_header = true;
            return self.paint_filter_popup();
        }
        Ok(())
    }

    pub(super) fn paint_filter_popup(&mut self) -> Result<()> {
        let Some(pop) = self.view2.filter.clone() else {
            return self
                .scene
                .paint_popup(&self.gpu, &self.fonts, None, &|_, _, _| {});
        };
        let s = self.scene.scale;
        let spec = self.model.facet_filter().clone();
        let can_save = self.can_save_folder_filter();
        let saved_match = can_save
            && !spec.is_empty()
            && self
                .folder_prefs
                .peek_filter(&self.model.path)
                .is_some_and(|f| f == spec);
        let rows = {
            let stats = self.model.category_stats();
            filter_ui::build_rows(pop.tab, stats, &spec)
        };
        let (pw, ph) = filter_ui::popup_size(rows.len(), s);
        let max_y = (self.scene.height as f32 - ph - 8.0 * s).max(8.0 * s);
        let py = pop.y.min(max_y);
        let at = Some((pop.x, py, pw.ceil() as u32, ph.ceil() as u32));
        let paint = move |p: &mut luna_ui::Painter, w: f32, h: f32| {
            filter_ui::paint(p, w, h, &pop, &rows, &spec, can_save, saved_match);
        };
        self.scene.paint_popup(&self.gpu, &self.fonts, at, &paint)
    }

    pub(super) fn filter_popup_hover(&mut self, x: f32, y: f32) -> Result<bool> {
        let Some(mut pop) = self.view2.filter.clone() else {
            return Ok(false);
        };
        let s = self.scene.scale;
        let spec = self.model.facet_filter().clone();
        let rows = filter_ui::build_rows(pop.tab, self.model.category_stats(), &spec);
        let next = filter_ui::hit_test(
            &pop,
            &rows,
            self.can_save_folder_filter(),
            spec.is_empty(),
            x,
            y,
            s,
        );
        if next != pop.hover {
            pop.hover = next;
            self.view2.filter = Some(pop);
            self.paint_filter_popup()?;
            self.request_frame();
        }
        Ok(true)
    }

    pub(super) fn filter_popup_wheel(&mut self, x: f32, y: f32, delta: i16) -> Result<bool> {
        let Some(mut pop) = self.view2.filter.clone() else {
            return Ok(false);
        };
        let s = self.scene.scale;
        let spec = self.model.facet_filter().clone();
        let rows = filter_ui::build_rows(pop.tab, self.model.category_stats(), &spec);
        let (pw, ph) = filter_ui::popup_size(rows.len(), s);
        if x < pop.x || x >= pop.x + pw || y < pop.y || y >= pop.y + ph {
            return Ok(false);
        }
        let max_sc = filter_ui::max_scroll(rows.len(), s);
        let step = -f32::from(delta) / 120.0 * 3.0 * 28.0 * s;
        pop.scroll = (pop.scroll + step).clamp(0.0, max_sc);
        self.view2.filter = Some(pop);
        self.paint_filter_popup()?;
        self.request_frame();
        Ok(true)
    }

    pub(super) fn filter_popup_click(&mut self, x: f32, y: f32) -> Result<bool> {
        let Some(pop) = self.view2.filter.clone() else {
            return Ok(false);
        };
        let s = self.scene.scale;
        let spec = self.model.facet_filter().clone();
        let rows = filter_ui::build_rows(pop.tab, self.model.category_stats(), &spec);
        let can_save = self.can_save_folder_filter();
        let hit = filter_ui::hit_test(&pop, &rows, can_save, spec.is_empty(), x, y, s);
        if let Some(h) = hit {
            self.on_filter_hit(h, &rows)?;
            return Ok(true);
        }
        let (pw, ph) = filter_ui::popup_size(rows.len(), s);
        if x >= pop.x && x < pop.x + pw && y >= pop.y && y < pop.y + ph {
            return Ok(true);
        }
        self.dismiss_filter_popup()?;
        self.request_frame();
        Ok(false)
    }

    pub(super) fn filter_popup_key(&mut self, vk: VIRTUAL_KEY) -> Option<Result<bool>> {
        self.view2.filter.as_ref()?;
        if vk == VK_ESCAPE {
            return Some(
                self.dismiss_filter_popup()
                    .and_then(|()| self.request_frame_ok())
                    .map(|()| true),
            );
        }
        None
    }

    fn can_save_folder_filter(&self) -> bool {
        !self.is_home()
            && !self.is_recycle()
            && !self.is_tag_view()
            && !self.model.path.is_empty()
            && !luna_core::shell_ns::is_shell_ns(&self.model.path)
    }

    fn on_filter_hit(&mut self, hit: FilterHit, rows: &[FilterRow]) -> Result<()> {
        match hit {
            FilterHit::Tab(tab) => {
                if let Some(p) = self.view2.filter.as_mut() {
                    if p.tab != tab {
                        p.tab = tab;
                        p.scroll = 0.0;
                        p.hover = None;
                    }
                }
            }
            FilterHit::AllCategories => {
                let mut next = self.model.facet_filter().clone();
                next.categories.clear();
                self.apply_facet_filter(next);
            }
            FilterHit::Category(cat) => {
                let mut next = self.model.facet_filter().clone();
                next.toggle_category(cat);
                self.apply_facet_filter(next);
            }
            FilterHit::Extension(idx) => {
                if let Some(FilterRow::Extension { ext, .. }) = rows.get(idx) {
                    let mut next = self.model.facet_filter().clone();
                    next.toggle_extension(ext);
                    self.apply_facet_filter(next);
                }
            }
            FilterHit::SaveFolder => {
                if self.can_save_folder_filter() {
                    let cur = self.model.facet_filter().clone();
                    let cleared = cur.is_empty();
                    self.folder_prefs
                        .set_filter(&self.model.path, (!cleared).then_some(cur));
                    self.folder_prefs.save_default();
                    if let Some(p) = self.view2.filter.as_mut() {
                        p.saved_flash = !cleared;
                    }
                    self.flash = Some(
                        crate::i18n::ts(if cleared {
                            "Folder filter cleared"
                        } else {
                            "Folder filter saved"
                        })
                        .to_owned(),
                    );
                    self.dirty_status = true;
                }
            }
            FilterHit::ClearFilters => {
                self.apply_facet_filter(FilterSpec::default());
                if let Some(p) = self.view2.filter.as_mut() {
                    p.saved_flash = false;
                }
            }
        }
        self.paint_filter_popup()?;
        self.request_frame_ok()
    }

    pub(super) fn apply_facet_filter(&mut self, next: FilterSpec) {
        self.model.set_facet_filter(next);
        self.sel.reset(self.model.entries.len());
        self.rebuild_groups();
        self.vp.row_h = self.row_height();
        self.vp.count = self.virtual_rows();
        self.vp.jump_to(0.0);
        self.dirty_list = true;
        self.dirty_header = true;
        self.dirty_status = true;
    }
}
