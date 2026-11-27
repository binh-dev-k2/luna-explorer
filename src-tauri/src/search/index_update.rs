use super::index::{
    is_skipped, unix_ms_to_sec, MftNode, MftVolumeIndex, EXTEND_FRN, MAX_TREE_DEPTH, NONE, ROOT_FRN,
};
use crate::search::mft::{ParsedMftRecord, FRN_MASK};
use std::collections::HashSet;

impl MftVolumeIndex {
    pub(super) fn mark_in_tree_and_count(&mut self) -> Vec<u32> {
        let mut child_count = vec![0u32; self.nodes.len()];
        let Some(&root_idx) = self.frn_to_idx.get(&ROOT_FRN) else {
            return child_count;
        };
        if !self.nodes[root_idx as usize].in_use || !self.nodes[root_idx as usize].is_dir {
            return child_count;
        }
        self.nodes[root_idx as usize].in_tree = true;
        let mut stack = vec![(root_idx, 0usize)];
        while let Some((u, depth)) = stack.pop() {
            if self.nodes[u as usize].is_reparse || depth >= MAX_TREE_DEPTH {
                continue;
            }
            let mut cur = self.nodes[u as usize].first_child;
            while cur != NONE {
                let (c, next) = (cur as usize, self.nodes[cur as usize].next_sibling);
                if !self.nodes[c].in_tree {
                    self.nodes[c].in_tree = true;
                    child_count[u as usize] = child_count[u as usize].saturating_add(1);
                    if self.nodes[c].is_dir {
                        stack.push((cur, depth + 1));
                    }
                }
                cur = next;
            }
        }
        child_count
    }

    pub(super) fn aggregate_bottom_up(&mut self, mut child_count: Vec<u32>) {
        let mut queue: Vec<u32> = child_count
            .iter()
            .enumerate()
            .filter_map(|(i, &c)| (self.nodes[i].in_tree && c == 0).then_some(i as u32))
            .collect();
        while let Some(u) = queue.pop() {
            let node = &self.nodes[u as usize];
            if node.frn == ROOT_FRN {
                continue;
            }
            let (p_frn, contrib) = (node.parent_frn, node.contrib());
            let Some(&p_idx) = self.frn_to_idx.get(&p_frn) else {
                continue;
            };
            self.nodes[p_idx as usize].apply_sub(contrib, true);
            child_count[p_idx as usize] = child_count[p_idx as usize].saturating_sub(1);
            if child_count[p_idx as usize] == 0 {
                queue.push(p_idx);
            }
        }
    }

    fn unlink_child(&mut self, parent_frn: u64, target_idx: u32) {
        let Some(&p_idx) = self.frn_to_idx.get(&parent_frn) else {
            return;
        };
        let (mut prev, mut cur) = (NONE, self.nodes[p_idx as usize].first_child);
        while cur != NONE {
            let next = self.nodes[cur as usize].next_sibling;
            if cur == target_idx {
                if prev == NONE {
                    self.nodes[p_idx as usize].first_child = next;
                } else {
                    self.nodes[prev as usize].next_sibling = next;
                }
                self.nodes[cur as usize].next_sibling = NONE;
                return;
            }
            (prev, cur) = (cur, next);
        }
    }

    pub(super) fn link_child(&mut self, parent_frn: u64, target_idx: u32) {
        if self.nodes[target_idx as usize].frn == parent_frn {
            return;
        }
        if let Some(&p_idx) = self
            .frn_to_idx
            .get(&parent_frn)
            .filter(|&&i| self.nodes[i as usize].is_dir)
        {
            self.nodes[target_idx as usize].next_sibling = self.nodes[p_idx as usize].first_child;
            self.nodes[p_idx as usize].first_child = target_idx;
        }
    }

    fn compute_in_tree(&self, parent_frn: u64, self_frn: u64) -> bool {
        let mut cur = parent_frn;
        for _ in 0..MAX_TREE_DEPTH {
            if cur == self_frn {
                return false;
            }
            let Some(&p_idx) = self.frn_to_idx.get(&cur) else {
                return false;
            };
            let p = &self.nodes[p_idx as usize];
            if !p.in_use || !p.is_dir || p.is_reparse {
                return false;
            }
            if cur == ROOT_FRN {
                return p.in_tree;
            }
            if p.parent_frn == cur {
                return false;
            }
            cur = p.parent_frn;
        }
        false
    }

    fn apply_contrib_up(
        &mut self,
        parent_frn: u64,
        self_frn: u64,
        d: (u64, u64, u64, u64),
        add: bool,
    ) {
        if d == (0, 0, 0, 0) {
            return;
        }
        let mut cur = parent_frn;
        for _ in 0..MAX_TREE_DEPTH {
            if cur == self_frn {
                break;
            }
            let Some(&p_idx) = self.frn_to_idx.get(&cur) else {
                break;
            };
            let p = &mut self.nodes[p_idx as usize];
            if !p.in_use || !p.in_tree || !p.is_dir || p.is_reparse {
                break;
            }
            p.apply_sub(d, add);
            if cur == ROOT_FRN || p.parent_frn == cur {
                break;
            }
            cur = p.parent_frn;
        }
    }

    /// Applies an incremental record create, update, move, or delete in O(depth) time.
    pub fn apply_record_update(&mut self, frn: u64, parsed: Option<ParsedMftRecord>) {
        let frn = frn & FRN_MASK;
        if frn == ROOT_FRN || frn < 16 || parsed.as_ref().is_some_and(|r| r.base_frn != 0) {
            return;
        }
        if let Some(&idx) = self.frn_to_idx.get(&frn) {
            self.update_existing_node(idx, frn, parsed);
        } else if let Some(rec) = parsed {
            self.insert_live_node(frn, rec);
        }
    }

    fn update_existing_node(&mut self, idx: u32, frn: u64, parsed: Option<ParsedMftRecord>) {
        let old_parent = self.nodes[idx as usize].parent_frn;
        let old_contrib = self.nodes[idx as usize].contrib();
        self.apply_contrib_up(old_parent, frn, old_contrib, false);
        self.unlink_child(old_parent, idx);
        let Some(rec) = parsed.filter(|r| r.in_use && r.parent_frn != EXTEND_FRN) else {
            let n = &mut self.nodes[idx as usize];
            (
                n.in_use,
                n.in_tree,
                n.own_size,
                n.own_allocated,
                n.first_child,
            ) = (false, false, 0, 0, NONE);
            (n.sub_size, n.sub_allocated, n.sub_files, n.sub_folders) = (0, 0, 0, 0);
            return;
        };
        let new_parent = rec.parent_frn & FRN_MASK;
        if self.node_name(&self.nodes[idx as usize]) != rec.name {
            let (off, len) = self.push_name(&rec.name);
            let n = &mut self.nodes[idx as usize];
            (n.name_off, n.name_len) = (off, len);
        }
        let in_tree = self.compute_in_tree(new_parent, frn);
        let node = &mut self.nodes[idx as usize];
        node.parent_frn = new_parent;
        node.in_use = true;
        node.is_dir = rec.is_dir;
        node.is_reparse = rec.is_reparse;
        node.is_cloud = rec.is_cloud;
        node.in_tree = in_tree;
        node.own_size = if rec.is_dir { 0 } else { rec.size };
        node.own_allocated = if rec.is_dir { 0 } else { rec.allocated };
        node.modified_sec = unix_ms_to_sec(rec.modified);
        let new_contrib = node.contrib();
        self.link_child(new_parent, idx);
        self.apply_contrib_up(new_parent, frn, new_contrib, true);
    }

    fn insert_live_node(&mut self, frn: u64, rec: ParsedMftRecord) {
        let parent_frn = rec.parent_frn & FRN_MASK;
        if !rec.in_use || is_skipped(frn, parent_frn) {
            return;
        }
        let Ok(idx) = u32::try_from(self.nodes.len()) else {
            return;
        };
        let in_tree = self.compute_in_tree(parent_frn, frn);
        let (off, len) = self.push_name(&rec.name);
        self.nodes
            .push(MftNode::from_record(frn, &rec, off, len, in_tree));
        self.frn_to_idx.insert(frn, idx);
        let contrib = self.nodes[idx as usize].contrib();
        self.link_child(parent_frn, idx);
        self.apply_contrib_up(parent_frn, frn, contrib, true);
    }

    /// Applies a batch of USN record updates, ordering newly created parent dirs before children.
    pub fn apply_batch_updates(&mut self, updates: Vec<(u64, Option<ParsedMftRecord>)>) {
        let (mut dirs, others): (Vec<_>, Vec<_>) = updates
            .into_iter()
            .partition(|(_, p)| matches!(p, Some(r) if r.in_use && r.is_dir));
        while !dirs.is_empty() {
            let pending: HashSet<u64> = dirs.iter().map(|(f, _)| f & FRN_MASK).collect();
            let (mut next, mut progressed) = (Vec::new(), false);
            for (frn, rec) in dirs {
                let p_frn = rec.as_ref().map_or(0, |r| r.parent_frn & FRN_MASK);
                if p_frn != (frn & FRN_MASK) && pending.contains(&p_frn) {
                    next.push((frn, rec));
                } else {
                    self.apply_record_update(frn, rec);
                    progressed = true;
                }
            }
            if !progressed {
                for (frn, rec) in next {
                    self.apply_record_update(frn, rec);
                }
                break;
            }
            dirs = next;
        }
        for (frn, rec) in others {
            self.apply_record_update(frn, rec);
        }
    }
}
