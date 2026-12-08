//! Compaction and incremental delta mutation for SoA `VolumeIndex`.

use crate::ntfs_soa::{NameInterner, ATTR_DIR, ATTR_TOMBSTONE, ROOT_PARENT};
use crate::ntfs_store::{
    is_system_metafile, UsnDelta, UsnDeltaKind, VolumeIndex, MFT_MASK, ROOT_REF,
};

impl VolumeIndex {
    pub fn compact_tombstones(&mut self) {
        if self.active_len() == self.attrs.len() {
            return;
        }
        let n = self.attrs.len();
        let mut remap = vec![u32::MAX; n];
        let mut next_idx = 0u32;
        for (i, &a) in self.attrs.iter().enumerate() {
            if a & ATTR_TOMBSTONE == 0 {
                remap[i] = next_idx;
                next_idx += 1;
            }
        }
        let mut npid = Vec::with_capacity(next_idx as usize);
        let mut nnid = Vec::with_capacity(next_idx as usize);
        let mut nattrs = Vec::with_capacity(next_idx as usize);
        for i in 0..n {
            if remap[i] == u32::MAX {
                continue;
            }
            let p = self.parent_id[i];
            let new_p = if p == ROOT_PARENT {
                ROOT_PARENT
            } else {
                remap.get(p as usize).copied().unwrap_or(ROOT_PARENT)
            };
            npid.push(new_p);
            nnid.push(self.name_id[i]);
            nattrs.push(self.attrs[i]);
        }
        self.dir_refs.retain_mut(|&mut (_, ref mut id)| {
            if let Some(&mapped) = remap.get(*id as usize) {
                if mapped != u32::MAX {
                    *id = mapped;
                    return true;
                }
            }
            false
        });
        for v in self.extra_refs.values_mut() {
            if let Some(&mapped) = remap.get(*v as usize) {
                *v = mapped;
            }
        }
        self.extra_refs.retain(|_, v| *v != u32::MAX);
        self.parent_id = npid;
        self.name_id = nnid;
        self.attrs = nattrs;
        self.set_active_len(next_idx as usize);
    }

    pub fn apply_deltas(&mut self, deltas: &[UsnDelta]) {
        if deltas.is_empty() {
            return;
        }
        let mut interner = NameInterner::from_existing(std::mem::take(&mut self.names));
        for d in deltas {
            let key = d.file_ref & MFT_MASK;
            match &d.kind {
                UsnDeltaKind::Delete => {
                    let found = self
                        .extra_refs
                        .remove(&key)
                        .or_else(|| self.find_dir_id(key));
                    if let Some(idx) = found {
                        self.mark_tombstone(idx as usize);
                    }
                }
                UsnDeltaKind::Upsert {
                    parent_ref,
                    is_dir,
                    name,
                } => {
                    if is_system_metafile(name, *parent_ref) {
                        continue;
                    }
                    let pid = match parent_ref & MFT_MASK {
                        0 | ROOT_REF => ROOT_PARENT,
                        pr => self
                            .find_dir_id(pr)
                            .or_else(|| self.extra_refs.get(&pr).copied())
                            .unwrap_or(ROOT_PARENT),
                    };
                    let nid = interner.intern(name);
                    let a = if *is_dir { ATTR_DIR } else { 0 };
                    let existing = self
                        .extra_refs
                        .get(&key)
                        .copied()
                        .or_else(|| self.find_dir_id(key));
                    if let Some(idx) = existing {
                        let i = idx as usize;
                        if (self.attrs[i] & ATTR_TOMBSTONE) != 0 {
                            self.set_active_len(self.active_len() + 1);
                        }
                        self.parent_id[i] = pid;
                        self.name_id[i] = nid;
                        self.attrs[i] = a;
                    } else {
                        let idx = self.parent_id.len() as u32;
                        self.parent_id.push(pid);
                        self.name_id.push(nid);
                        self.attrs.push(a);
                        self.set_active_len(self.active_len() + 1);
                        self.extra_refs.insert(key, idx);
                        if *is_dir {
                            self.dir_refs.push((key, idx));
                            self.dir_refs.sort_unstable_by_key(|&(r, _)| r);
                        }
                    }
                }
            }
            if d.usn > self.next_usn {
                self.next_usn = d.usn;
            }
        }
        self.names = interner.finish();
        if self.attrs.len() > self.active_len().saturating_mul(2).max(1024) {
            self.compact_tombstones();
        }
    }
}
