//! Parked tab state container (kept separate from `tabs.rs` to keep file sizes small).

use super::super::*;

/// State parked while a tab is in the background.
pub(in super::super) struct TabState {
    pub(super) model: DirModel,
    pub(super) history: History,
    pub(super) sel: Selection,
    pub(super) view: crate::layout::View,
    pub(super) offset: f32,
    /// Saved Miller column stack when `view == View::Columns`.
    pub(super) columns: Vec<String>,
    /// Deferred opening for restored background tabs (avoids listing all tabs at startup).
    pub(super) needs_open: bool,
    /// Selected names to re-select when a background refresh completes.
    pub(super) pending: Option<Vec<String>>,
}

impl TabState {
    /// Applies listing results that arrived while parked. Returns `true` when entries changed.
    pub(in super::super) fn drain(&mut self) -> bool {
        let was_busy = self.model.is_busy();
        let changed = self.model.drain();
        if changed && was_busy && !self.model.is_busy() {
            self.sel.reset(self.model.entries.len());
            for name in self.pending.take().unwrap_or_default() {
                let hit = self
                    .model
                    .entries
                    .iter()
                    .position(|e| e.name.eq_ignore_ascii_case(&name));
                if let Some(i) = hit {
                    self.sel.toggle(i);
                }
            }
        }
        changed
    }

    /// Re-lists this parked pane in the background, keeping its selection by name.
    pub(in super::super) fn refresh(&mut self, notify: impl Fn() + Send + 'static) {
        if self.needs_open {
            return;
        }
        let names = self
            .sel
            .indices()
            .into_iter()
            .filter_map(|i| self.model.entries.get(i))
            .map(|e| e.name.clone())
            .collect();
        self.pending = Some(names);
        self.model.refresh(notify);
    }

    pub(in super::super) fn path(&self) -> &str {
        &self.model.path
    }

    /// A new pane/tab state around an already opened model.
    pub(in super::super) fn fresh(model: DirModel, view: crate::layout::View) -> Self {
        Self {
            model,
            history: History::default(),
            sel: Selection::default(),
            view,
            offset: 0.0,
            columns: Vec::new(),
            needs_open: false,
            pending: None,
        }
    }

    /// Deferred restored tab: stores path, view, scroll and columns without opening yet.
    pub(in super::super) fn lazy(
        path: String,
        view: crate::layout::View,
        offset: f32,
        columns: Vec<String>,
    ) -> Self {
        let mut model = DirModel::new();
        model.path = path;
        Self {
            model,
            history: History::default(),
            sel: Selection::default(),
            view,
            offset,
            columns,
            needs_open: true,
            pending: None,
        }
    }

    pub(in super::super) fn view_scroll_cols(&self) -> (crate::layout::View, f32, &[String]) {
        (self.view, self.offset, &self.columns)
    }

    pub(in super::super) fn mark_stale(&mut self) {
        if !self.needs_open {
            self.needs_open = true;
        }
    }

    pub(in super::super) fn is_lazy(&self) -> bool {
        self.needs_open
    }
}
