//! Compact Struct-of-Arrays (SoA) storage and deduplicated UTF-8 NameTable for search index.

use std::collections::HashMap;

pub const ATTR_DIR: u8 = 1 << 0;
pub const ATTR_HIDDEN: u8 = 1 << 1;
pub const ATTR_SYSTEM: u8 = 1 << 2;
pub const ATTR_TOMBSTONE: u8 = 1 << 7;
pub const ROOT_PARENT: u32 = u32::MAX;

/// Shared deduplicated UTF-8 string pool: every distinct name is stored once in contiguous memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameTable {
    pub data: Vec<u8>,
    pub offsets: Vec<u32>,
}

impl Default for NameTable {
    fn default() -> Self {
        Self {
            data: Vec::new(),
            offsets: vec![0],
        }
    }
}

impl NameTable {
    pub fn len(&self) -> usize {
        self.offsets.len().saturating_sub(1)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    pub fn get(&self, id: u32) -> &str {
        let i = id as usize;
        if i + 1 >= self.offsets.len() {
            return "";
        }
        let s = self.offsets[i] as usize;
        let e = self.offsets[i + 1] as usize;
        std::str::from_utf8(self.data.get(s..e).unwrap_or_default()).unwrap_or_default()
    }

    pub fn memory_bytes(&self) -> usize {
        self.data.capacity() + self.offsets.capacity() * size_of::<u32>()
    }

    pub fn shrink_to_fit(&mut self) {
        self.data.shrink_to_fit();
        self.offsets.shrink_to_fit();
    }

    /// Evaluates `pred` once per distinct name in parallel and returns a per-name score byte (`0` = no match).
    pub fn match_parallel(&self, pred: &(impl Fn(&str) -> u8 + Sync)) -> Vec<u8> {
        let n = self.len();
        let mut out = vec![0u8; n];
        if n == 0 {
            return out;
        }
        if n < 2048 {
            for (i, slot) in out.iter_mut().enumerate() {
                *slot = pred(self.get(i as u32));
            }
            return out;
        }
        let threads = std::thread::available_parallelism()
            .map_or(2, |c| c.get())
            .clamp(2, 8);
        let chunk_len = n.div_ceil(threads);
        std::thread::scope(|scope| {
            let mut base = 0usize;
            for chunk in out.chunks_mut(chunk_len) {
                let start = base;
                base += chunk.len();
                scope.spawn(move || {
                    for (local_i, slot) in chunk.iter_mut().enumerate() {
                        *slot = pred(self.get((start + local_i) as u32));
                    }
                });
            }
        });
        out
    }
}

/// Incremental deduplicating builder for [`NameTable`] (stores only FNV-1a hash -> small id list, zero duplicate Strings).
pub struct NameInterner {
    pub table: NameTable,
    buckets: HashMap<u64, Vec<u32>>,
}

impl Default for NameInterner {
    fn default() -> Self {
        Self::with_capacity(0)
    }
}

impl NameInterner {
    pub fn with_capacity(names_hint: usize) -> Self {
        Self {
            table: NameTable::default(),
            buckets: HashMap::with_capacity(names_hint),
        }
    }

    pub fn from_existing(table: NameTable) -> Self {
        let mut buckets: HashMap<u64, Vec<u32>> = HashMap::with_capacity(table.len());
        for id in 0..table.len() as u32 {
            let s = table.get(id);
            buckets.entry(fnv1a(s.as_bytes())).or_default().push(id);
        }
        Self { table, buckets }
    }

    pub fn intern(&mut self, s: &str) -> u32 {
        let h = fnv1a(s.as_bytes());
        if let Some(ids) = self.buckets.get(&h) {
            for &id in ids {
                if self.table.get(id) == s {
                    return id;
                }
            }
        }
        let id = self.table.len() as u32;
        self.table.data.extend_from_slice(s.as_bytes());
        self.table.offsets.push(self.table.data.len() as u32);
        self.buckets.entry(h).or_default().push(id);
        id
    }

    pub fn finish(self) -> NameTable {
        self.table
    }
}

#[inline]
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}
