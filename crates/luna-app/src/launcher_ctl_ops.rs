//! Pin/hide helpers and overlay paint for the quick launcher.

use super::App;
use crate::i18n::ts;
use crate::launcher::{self, Item};
use windows::core::Result;

impl App {
    pub(super) fn toggle_pin_selected_launcher(&mut self) -> Result<()> {
        let Some(path) = self.highlighted_launcher_path() else {
            return Ok(());
        };
        let pinned = self.view2.launcher_prefs.toggle_pin(&path);
        self.view2.save_launcher_prefs();
        self.flash = Some(
            ts(if pinned {
                "Pinned in Launcher"
            } else {
                "Unpinned from Launcher"
            })
            .to_owned(),
        );
        self.dirty_status = true;
        self.launcher_changed()
    }

    pub(super) fn hide_selected_launcher(&mut self) -> Result<()> {
        let Some(path) = self.highlighted_launcher_path() else {
            return Ok(());
        };
        self.view2.launcher_prefs.hide(&path);
        self.view2.save_launcher_prefs();
        self.flash = Some(ts("Hidden from Launcher results").to_owned());
        self.dirty_status = true;
        self.launcher_changed()
    }

    fn highlighted_launcher_path(&self) -> Option<String> {
        let l = self.launcher.as_ref()?;
        l.hot
            .and_then(|i| l.results.get(i))
            .and_then(|&idx| l.items.get(idx))
            .map(|it| it.path.clone())
    }

    /// Paints the launcher overlay. `false` when closed.
    pub(in crate::app) fn paint_launcher(&mut self) -> Result<bool> {
        let Some(l) = &self.launcher else {
            return Ok(false);
        };
        let results: Vec<&Item> = l.results.iter().filter_map(|&i| l.items.get(i)).collect();
        let pinned: Vec<bool> = results
            .iter()
            .map(|it| self.view2.launcher_prefs.is_pinned(&it.path))
            .collect();
        let view = launcher::View {
            field: &l.view,
            results,
            pinned,
            empty_query: l.field.text().trim().is_empty(),
            hot: l.hot,
            empty_hint: ts("Nothing matches"),
        };
        let paint = |p: &mut luna_ui::Painter, w: f32, h: f32| launcher::paint(p, w, h, &view);
        self.scene
            .paint_overlay(&self.gpu, &self.fonts, Some(&paint))?;
        Ok(true)
    }
}
