//! Safe bounds-checked Huffman LUT and bit-reader for JPEG DC thumbnail decoding.
//! Inspired by fast DC-only JPEG thumbnail techniques from rustyfiles (MIT).

pub(crate) struct HuffTable {
    fast: [(u8, u8); 1024],
    min_code: [i32; 17],
    max_code: [i32; 17],
    val_ptr: [usize; 17],
    huff_val: Vec<u8>,
}

impl HuffTable {
    pub fn from_dht(bits: &[u8; 16], vals: &[u8]) -> Option<Self> {
        let total: usize = bits.iter().map(|&b| usize::from(b)).sum();
        if total != vals.len() || total > 256 {
            return None;
        }
        let mut huff_size = Vec::with_capacity(total);
        for (len_idx, &count) in bits.iter().enumerate() {
            let len = (len_idx + 1) as u8;
            for _ in 0..count {
                huff_size.push(len);
            }
        }
        let mut huff_code = vec![0u16; total];
        let mut code: u32 = 0;
        let mut si = huff_size.first().copied().unwrap_or(0);
        for (k, &sz) in huff_size.iter().enumerate() {
            while si < sz {
                code <<= 1;
                si += 1;
            }
            if code >= (1u32 << sz) {
                return None;
            }
            huff_code[k] = code as u16;
            code += 1;
        }
        let mut min_code = [0i32; 17];
        let mut max_code = [-1i32; 17];
        let mut val_ptr = [0usize; 17];
        let mut j = 0usize;
        for l in 1..=16 {
            let c = usize::from(bits[l - 1]);
            if c > 0 {
                val_ptr[l] = j;
                min_code[l] = i32::from(huff_code[j]);
                j += c;
                max_code[l] = i32::from(huff_code[j - 1]);
            }
        }
        let mut fast = [(0u8, 0u8); 1024];
        for (k, &sz) in huff_size.iter().enumerate() {
            if sz <= 10 {
                let shift = 10 - sz;
                let base = usize::from(huff_code[k]) << shift;
                let span = 1usize << shift;
                let sym = vals[k];
                for slot in &mut fast[base..base + span] {
                    *slot = (sz, sym);
                }
            }
        }
        Some(Self {
            fast,
            min_code,
            max_code,
            val_ptr,
            huff_val: vals.to_vec(),
        })
    }
}

pub(crate) struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    cnt: u8,
    hit_marker: bool,
}

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            buf: 0,
            cnt: 0,
            hit_marker: false,
        }
    }

    #[inline(always)]
    fn fill(&mut self) {
        while self.cnt <= 24 && !self.hit_marker {
            if let Some(chunk) = self.data.get(self.pos..self.pos + 4) {
                let b = [chunk[0], chunk[1], chunk[2], chunk[3]];
                if !b.contains(&0xFF) {
                    self.buf = (self.buf << 32) | u64::from(u32::from_be_bytes(b));
                    self.cnt += 32;
                    self.pos += 4;
                    continue;
                }
            }
            let Some(&b) = self.data.get(self.pos) else {
                break;
            };
            if b == 0xFF {
                let Some(&next) = self.data.get(self.pos + 1) else {
                    self.hit_marker = true;
                    break;
                };
                if next == 0x00 {
                    self.pos += 2;
                    self.buf = (self.buf << 8) | 0xFF;
                    self.cnt += 8;
                } else {
                    self.hit_marker = true;
                    break;
                }
            } else {
                self.pos += 1;
                self.buf = (self.buf << 8) | u64::from(b);
                self.cnt += 8;
            }
        }
        // Pad remaining buffer slots up to >=16 bits if stream ended near EOF/marker.
        if self.cnt < 16 {
            while self.cnt <= 56 && !self.hit_marker {
                let Some(&b) = self.data.get(self.pos) else {
                    break;
                };
                if b == 0xFF {
                    let Some(&next) = self.data.get(self.pos + 1) else {
                        self.hit_marker = true;
                        break;
                    };
                    if next == 0x00 {
                        self.pos += 2;
                        self.buf = (self.buf << 8) | 0xFF;
                        self.cnt += 8;
                    } else {
                        self.hit_marker = true;
                        break;
                    }
                } else {
                    self.pos += 1;
                    self.buf = (self.buf << 8) | u64::from(b);
                    self.cnt += 8;
                }
            }
        }
    }

    #[inline(always)]
    fn ensure(&mut self, n: u8) {
        if self.cnt < n && !self.hit_marker {
            self.fill();
        }
    }

    pub fn advance_after_marker(&mut self) -> Option<()> {
        let mut p = self.pos;
        while p + 1 < self.data.len() {
            if self.data[p] == 0xFF {
                let nxt = self.data[p + 1];
                if (0xD0..=0xD7).contains(&nxt) {
                    self.pos = p + 2;
                    self.cnt = 0;
                    self.buf = 0;
                    self.hit_marker = false;
                    return Some(());
                }
                if nxt == 0x00 {
                    p += 2;
                    continue;
                }
                if nxt != 0xFF {
                    return None;
                }
            }
            p += 1;
        }
        None
    }

    #[inline(always)]
    fn read_bit(&mut self) -> Option<i32> {
        self.ensure(1);
        if self.cnt == 0 {
            return None;
        }
        self.cnt -= 1;
        Some(((self.buf >> self.cnt) & 1) as i32)
    }

    #[inline(always)]
    pub fn decode_huff(&mut self, tbl: &HuffTable) -> Option<u8> {
        self.ensure(10);
        if self.cnt >= 10 {
            let idx = ((self.buf >> (self.cnt - 10)) & 0x3FF) as usize;
            let (len, sym) = tbl.fast[idx];
            if len != 0 {
                self.cnt -= len;
                return Some(sym);
            }
        } else if self.cnt > 0 {
            let miss = 10 - self.cnt;
            let idx = (((self.buf << miss) | ((1u64 << miss) - 1)) & 0x3FF) as usize;
            let (len, sym) = tbl.fast[idx];
            if len != 0 && len <= self.cnt {
                self.cnt -= len;
                return Some(sym);
            }
        }
        let mut code = 0i32;
        for l in 1..=16 {
            let bit = self.read_bit()?;
            code = (code << 1) | bit;
            if tbl.max_code[l] >= 0 && code <= tbl.max_code[l] {
                let offset = (code - tbl.min_code[l]) as usize;
                let idx = tbl.val_ptr[l].checked_add(offset)?;
                return tbl.huff_val.get(idx).copied();
            }
        }
        None
    }

    #[inline(always)]
    pub fn receive_extend(&mut self, bits: u8) -> Option<i32> {
        if bits == 0 {
            return Some(0);
        }
        if bits > 16 {
            return None;
        }
        self.ensure(bits);
        if self.cnt < bits {
            return None;
        }
        let v = ((self.buf >> (self.cnt - bits)) & ((1u64 << bits) - 1)) as i32;
        self.cnt -= bits;
        let vt = 1i32 << (bits - 1);
        Some(if v < vt { v + (-1i32 << bits) + 1 } else { v })
    }

    #[inline(always)]
    pub fn skip_bits(&mut self, bits: u8) -> Option<()> {
        if bits == 0 {
            return Some(());
        }
        if bits > 16 {
            return None;
        }
        self.ensure(bits);
        if self.cnt < bits {
            return None;
        }
        self.cnt -= bits;
        Some(())
    }

    #[inline(always)]
    pub fn skip_ac(&mut self, ac_tbl: &HuffTable) -> Option<()> {
        let mut k = 1usize;
        while k < 64 {
            self.ensure(26);
            if self.cnt >= 10 {
                let idx = ((self.buf >> (self.cnt - 10)) & 0x3FF) as usize;
                let (len, sym) = ac_tbl.fast[idx];
                if len != 0 {
                    if sym == 0x00 {
                        self.cnt -= len;
                        return Some(());
                    }
                    if sym == 0xF0 {
                        self.cnt -= len;
                        k += 16;
                        continue;
                    }
                    let run = usize::from(sym >> 4);
                    let size = sym & 0x0F;
                    k += run + 1;
                    if k > 64 {
                        return None;
                    }
                    let total = len + size;
                    if self.cnt >= total {
                        self.cnt -= total;
                        continue;
                    }
                    self.cnt -= len;
                    self.skip_bits(size)?;
                    continue;
                }
            }
            let sym = self.decode_huff(ac_tbl)?;
            if sym == 0x00 {
                return Some(());
            }
            if sym == 0xF0 {
                k += 16;
                continue;
            }
            let run = usize::from(sym >> 4);
            let size = sym & 0x0F;
            k += run + 1;
            if k > 64 {
                return None;
            }
            if size > 0 {
                self.skip_bits(size)?;
            }
        }
        Some(())
    }
}
