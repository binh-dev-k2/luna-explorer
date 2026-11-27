use crate::model::DirSizeItem;
use crate::search::mft::{ParsedMftRecord, FRN_MASK};
use std::collections::HashMap;

pub(super) const NONE: u32 = u32::MAX;
pub(super) const ROOT_FRN: u64 = 5;
pub(super) const EXTEND_FRN: u64 = 11;
pub(super) const MAX_TREE_DEPTH: usize = 256;

/// Immediate child metrics and recursive folder totals resolved from `$MFT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MftDirMetrics {
    pub items: Vec<DirSizeItem>,
    pub total_size: u64,
    pub total_allocated: u64,
    pub total_files: u64,
    pub total_folders: u64,
}

pub(super) fn unix_ms_to_sec(ms: i64) -> u32 {
    if ms <= 0 {
        0
    } else {
        (ms / 1000).min(i64::from(u32::MAX)) as u32
    }
}

pub(super) struct MftNode {
    pub(super) frn: u64,
    pub(super) parent_frn: u64,
    pub(super) name_off: u32,
    pub(super) name_len: u32,
    pub(super) modified_sec: u32,
    pub(super) own_size: u64,
    pub(super) own_allocated: u64,
    pub(super) sub_size: u64,
    pub(super) sub_allocated: u64,
    pub(super) sub_files: u64,
    pub(super) sub_folders: u64,
    pub(super) first_child: u32,
    pub(super) next_sibling: u32,
    pub(super) in_use: bool,
    pub(super) is_dir: bool,
    pub(super) is_reparse: bool,
    pub(super) is_cloud: bool,
    pub(super) in_tree: bool,
}

impl MftNode {
    pub(super) fn from_record(
        frn: u64,
        rec: &ParsedMftRecord,
        name_off: u32,
        name_len: u32,
        in_tree: bool,
    ) -> Self {
        Self {
            frn,
            parent_frn: rec.parent_frn & FRN_MASK,
            name_off,
            name_len,
            modified_sec: unix_ms_to_sec(rec.modified),
            own_size: if rec.is_dir { 0 } else { rec.size },
            own_allocated: if rec.is_dir { 0 } else { rec.allocated },
            sub_size: 0,
            sub_allocated: 0,
            sub_files: 0,
            sub_folders: 0,
            first_child: NONE,
            next_sibling: NONE,
            in_use: true,
            is_dir: rec.is_dir,
            is_reparse: rec.is_reparse,
            is_cloud: rec.is_cloud,
            in_tree,
        }
    }

    pub(super) fn contrib(&self) -> (u64, u64, u64, u64) {
        if !self.in_use || !self.in_tree {
            (0, 0, 0, 0)
        } else if !self.is_dir {
            (self.own_size, self.own_allocated, 1, 0)
        } else if self.is_reparse {
            (0, 0, 0, 1)
        } else {
            (
                self.sub_size,
                self.sub_allocated,
                self.sub_files,
                self.sub_folders.saturating_add(1),
            )
        }
    }

    pub(super) fn apply_sub(&mut self, d: (u64, u64, u64, u64), add: bool) {
        let op = if add {
            u64::saturating_add
        } else {
            u64::saturating_sub
        };
        self.sub_size = op(self.sub_size, d.0);
        self.sub_allocated = op(self.sub_allocated, d.1);
        self.sub_files = op(self.sub_files, d.2);
        self.sub_folders = op(self.sub_folders, d.3);
    }
}

/// In-memory NTFS directory tree with O(1) path segment lookup and O(depth) updates.
pub struct MftVolumeIndex {
    drive: char,
    pub(super) nodes: Vec<MftNode>,
    pub(super) frn_to_idx: HashMap<u64, u32>,
    name_arena: String,
}

pub(super) fn is_skipped(frn: u64, parent_frn: u64) -> bool {
    (frn < 16 && frn != ROOT_FRN) || parent_frn == EXTEND_FRN
}

fn name_eq_ci(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(b)
    } else {
        a.to_lowercase() == b.to_lowercase()
    }
}

impl MftVolumeIndex {
    /// Builds a complete volume index by linking parsed `$MFT` records bottom-up.
    pub fn build(
        drive: char,
        estimated_records: usize,
        records: impl Iterator<Item = ParsedMftRecord>,
    ) -> Self {
        let cap = estimated_records.min(2_500_000);
        let mut index = Self {
            drive: drive.to_ascii_uppercase(),
            nodes: Vec::with_capacity(cap),
            frn_to_idx: HashMap::with_capacity(cap),
            name_arena: String::with_capacity(cap.saturating_mul(20).min(64 * 1024 * 1024)),
        };
        let mut extensions = Vec::new();
        for rec in records {
            index.ingest_build_record(rec, &mut extensions);
        }
        for (base_frn, size, alloc) in extensions {
            if let Some(&idx) = index.frn_to_idx.get(&base_frn) {
                let n = &mut index.nodes[idx as usize];
                if !n.is_dir {
                    n.own_size = n.own_size.saturating_add(size);
                    if !n.is_cloud {
                        n.own_allocated = n.own_allocated.saturating_add(alloc);
                    }
                }
            }
        }
        for idx in 0..index.nodes.len() {
            let (frn, p_frn) = (index.nodes[idx].frn, index.nodes[idx].parent_frn);
            if frn != ROOT_FRN {
                index.link_child(p_frn, idx as u32);
            }
        }
        let child_count = index.mark_in_tree_and_count();
        index.aggregate_bottom_up(child_count);
        index
    }

    pub(super) fn push_name(&mut self, name: &str) -> (u32, u32) {
        let off = u32::try_from(self.name_arena.len()).unwrap_or(u32::MAX);
        let len = u32::try_from(name.len()).unwrap_or(0);
        if off != u32::MAX {
            self.name_arena.push_str(name);
        }
        (off, len)
    }

    pub(super) fn node_name(&self, node: &MftNode) -> &str {
        let start = node.name_off as usize;
        self.name_arena
            .get(start..start.saturating_add(node.name_len as usize))
            .unwrap_or("")
    }

    fn ingest_build_record(&mut self, rec: ParsedMftRecord, extensions: &mut Vec<(u64, u64, u64)>) {
        let (frn, parent_frn) = (rec.frn & FRN_MASK, rec.parent_frn & FRN_MASK);
        if is_skipped(frn, parent_frn) {
            return;
        }
        if rec.base_frn != 0 {
            if rec.in_use && (rec.size > 0 || rec.allocated > 0) {
                extensions.push((rec.base_frn & FRN_MASK, rec.size, rec.allocated));
            }
            return;
        }
        if !rec.in_use {
            return;
        }
        let Ok(idx) = u32::try_from(self.nodes.len()) else {
            return;
        };
        let (off, len) = self.push_name(&rec.name);
        self.nodes
            .push(MftNode::from_record(frn, &rec, off, len, false));
        self.frn_to_idx.insert(frn, idx);
    }

    fn find_child_ci(&self, parent_idx: u32, seg: &str) -> Option<u32> {
        let mut cur = self.nodes[parent_idx as usize].first_child;
        while cur != NONE {
            let node = &self.nodes[cur as usize];
            if node.in_use && node.in_tree && name_eq_ci(self.node_name(node), seg) {
                return Some(cur);
            }
            cur = node.next_sibling;
        }
        None
    }

    fn child_dir_item(&self, child: &MftNode) -> DirSizeItem {
        let (sz, al, fl, fd) = if !child.is_dir {
            (child.own_size, child.own_allocated, 1, 0)
        } else if child.is_reparse {
            (0, 0, 0, 0)
        } else {
            (
                child.sub_size,
                child.sub_allocated,
                child.sub_files,
                child.sub_folders,
            )
        };
        DirSizeItem {
            name: self.node_name(child).to_owned(),
            size: sz,
            allocated: al,
            files: fl,
            folders: fd,
            scanning: false,
        }
    }

    /// Resolves an extended directory path (`\\?\X:\...`) to its internal node index.
    pub(crate) fn resolve_dir_idx(&self, extended_dir: &str) -> Option<u32> {
        let body = extended_dir.strip_prefix(r"\\?\")?;
        let b = body.as_bytes();
        if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
            return None;
        }
        if (b[0] as char).to_ascii_uppercase() != self.drive {
            return None;
        }
        let mut cur_idx = *self.frn_to_idx.get(&ROOT_FRN)?;
        for seg in body[3..]
            .trim_end_matches('\\')
            .split('\\')
            .filter(|s| !s.is_empty())
        {
            cur_idx = self.find_child_ci(cur_idx, seg)?;
        }
        let target = &self.nodes[cur_idx as usize];
        (target.in_use && target.in_tree && target.is_dir && !target.is_reparse).then_some(cur_idx)
    }

    /// Lazily reconstructs `(full_path, parent_dir)` for node `idx` by walking `parent_frn`.
    pub fn build_path(&self, idx: u32) -> Option<(String, String)> {
        let node = self.nodes.get(idx as usize)?;
        if !node.in_use || !node.in_tree || node.frn == ROOT_FRN {
            return None;
        }
        let mut segments = Vec::with_capacity(8);
        segments.push(self.node_name(node));
        let mut parent_frn = node.parent_frn;
        for _ in 0..MAX_TREE_DEPTH {
            if parent_frn == ROOT_FRN {
                let mut parent = format!("{}:\\", self.drive);
                for seg in segments[1..].iter().rev() {
                    if !parent.ends_with('\\') {
                        parent.push('\\');
                    }
                    parent.push_str(seg);
                }
                let full = if parent.ends_with('\\') {
                    format!("{parent}{}", segments[0])
                } else {
                    format!("{parent}\\{}", segments[0])
                };
                return Some((full, parent));
            }
            let &p_idx = self.frn_to_idx.get(&parent_frn)?;
            let p_node = &self.nodes[p_idx as usize];
            if !p_node.in_use || !p_node.in_tree || p_node.parent_frn == parent_frn {
                return None;
            }
            segments.push(self.node_name(p_node));
            parent_frn = p_node.parent_frn;
        }
        None
    }

    /// Visits every live in-tree node under `scope_idx` (or whole volume when `None`).
    pub(super) fn for_each_live_node<F>(&self, scope_idx: Option<u32>, mut visit: F)
    where
        F: FnMut(u32, &MftNode, &str) -> bool,
    {
        if let Some(root) = scope_idx {
            let mut stack = vec![(root, 0usize)];
            while let Some((dir_idx, depth)) = stack.pop() {
                if depth >= MAX_TREE_DEPTH {
                    continue;
                }
                let mut cur = self.nodes[dir_idx as usize].first_child;
                while cur != NONE {
                    let node = &self.nodes[cur as usize];
                    if node.in_use && node.in_tree {
                        if !visit(cur, node, self.node_name(node)) {
                            return;
                        }
                        if node.is_dir && !node.is_reparse {
                            stack.push((cur, depth + 1));
                        }
                    }
                    cur = node.next_sibling;
                }
            }
            return;
        }
        for (idx, node) in self.nodes.iter().enumerate() {
            if node.in_use
                && node.in_tree
                && node.frn != ROOT_FRN
                && !visit(idx as u32, node, self.node_name(node))
            {
                return;
            }
        }
    }

    /// Queries immediate entries and recursive totals for an extended path (`\\?\X:\...`).
    pub fn query_dir(&self, extended_dir: &str) -> Option<MftDirMetrics> {
        let cur_idx = self.resolve_dir_idx(extended_dir)?;
        let target = &self.nodes[cur_idx as usize];
        let (mut items, mut child_idx) = (Vec::new(), target.first_child);
        while child_idx != NONE {
            let child = &self.nodes[child_idx as usize];
            if child.in_use && child.in_tree {
                items.push(self.child_dir_item(child));
            }
            child_idx = child.next_sibling;
        }
        Some(MftDirMetrics {
            items,
            total_size: target.sub_size,
            total_allocated: target.sub_allocated,
            total_files: target.sub_files,
            total_folders: target.sub_folders,
        })
    }
}
