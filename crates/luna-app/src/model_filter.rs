//! Faceted category/extension filtering and cached directory stats on [`DirModel`].

use super::DirModel;
use luna_core::file_category::{CategoryStats, FilterSpec};
use luna_core::search_query::SearchQuery;

impl DirModel {
    pub fn facet_filter(&self) -> &FilterSpec {
        &self.facet_filter
    }

    /// Updates the active Category / Extension filter without touching the disk.
    pub fn set_facet_filter(&mut self, spec: FilterSpec) {
        if self.facet_filter == spec {
            return;
        }
        self.facet_filter = spec;
        self.sync_filter_storage();
    }

    pub(super) fn has_any_filter(&self) -> bool {
        !self.filter.is_empty() || !self.facet_filter.is_empty()
    }

    pub(super) fn sync_filter_storage(&mut self) {
        if !self.has_any_filter() {
            self.filter_error = None;
            if let Some(full) = self.all.take() {
                self.entries = full;
            }
            return;
        }
        if self.all.is_none() {
            self.all = Some(std::mem::take(&mut self.entries));
        }
        self.refilter_combined();
    }

    pub(super) fn refilter_combined(&mut self) {
        let Some(all) = self.all.as_ref() else {
            return;
        };
        let facet = &self.facet_filter;
        if self.filter.is_empty() {
            self.filter_error = None;
            self.entries = all.iter().filter(|e| facet.matches(e)).cloned().collect();
            return;
        }
        match SearchQuery::parse(&self.filter) {
            Ok(parsed) => {
                self.filter_error = None;
                self.entries = all
                    .iter()
                    .filter(|e| parsed.matches_name(&e.name) && facet.matches(e))
                    .cloned()
                    .collect();
            }
            Err(err) => {
                self.filter_error = Some(err);
                self.entries.clear();
            }
        }
    }

    /// Cached per-category and per-extension counts computed over the unfiltered listing.
    pub fn category_stats(&mut self) -> &CategoryStats {
        let gen = self.stats_gen;
        let stale = self
            .stats_cache
            .as_ref()
            .is_none_or(|(cached_gen, _)| *cached_gen != gen);
        if stale {
            let source = self.all.as_deref().unwrap_or(&self.entries);
            self.stats_cache = Some((gen, CategoryStats::compute(source)));
        }
        &self.stats_cache.as_ref().expect("just populated").1
    }
}

#[cfg(test)]
mod tests {
    use super::DirModel;
    use luna_core::file_category::{FileCategory, FilterSpec};
    use luna_core::FileEntry;

    fn file(name: &str, is_dir: bool) -> FileEntry {
        FileEntry::new(name.into(), is_dir, 10, 0, 0, 0)
    }

    #[test]
    fn combines_search_query_with_facet_filter_and_keeps_full_stats() {
        let mut m = DirModel::new();
        m.show_virtual_entries(
            "test",
            vec![
                file("app.rs", false),
                file("app.png", false),
                file("icon.png", false),
                file("sub", true),
            ],
        );
        m.set_filter("app");
        assert_eq!(m.entries.len(), 2);

        let mut spec = FilterSpec::default();
        spec.toggle_category(FileCategory::ImagesAndGraphics);
        m.set_facet_filter(spec);
        let names: Vec<&str> = m.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["app.png"]);
        assert_eq!(m.category_stats().total, 4);
        assert_eq!(
            m.category_stats().count_of(FileCategory::ImagesAndGraphics),
            2
        );
    }
}
