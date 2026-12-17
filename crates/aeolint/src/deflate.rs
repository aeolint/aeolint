//! A deterministic DEFLATE encoder.
//!
//! Why not the system zlib? Because the share link has to be **the same
//! string on every machine**, and the platform's deflate is not:
//!
//! - Node's `CompressionStream('deflate-raw')` is backed by whatever zlib
//!   the runtime bundles. Node 18 bundles zlib 1.2.x; Node 24 bundles a
//!   patched 1.3.1 fork. The two produce **different bytes** for the same
//!   input — measurably so: 2836 bytes vs 2677 on the same report.
//! - zlib changed its deflate output between 1.2.x, 1.3.x and 1.4, so even
//!   "use zlib" is not a stable contract.
//!
//! A share link is an address for a piece of data. If the same audit produced
//! two different links on two machines, the link would stop being an address
//! and become a lottery ticket. So the encoder is **ours**: a fixed algorithm
//! with no platform dependency, whose output is a function of the input bytes
//! alone.
//!
//! The output is a plain raw-DEFLATE stream (RFC 1951), so the browser reads
//! it with the native `DecompressionStream('deflate-raw')` — no library
//! needed there either.
//!
//! The algorithm:
//!
//! 1. **LZ77** — greedy longest match over a hash chain of 3-byte prefixes.
//! 2. **One dynamic-Huffman block** — literal/length and distance alphabets
//!    are Huffman-coded, and the code lengths themselves are run-length coded
//!    with the 16/17/18 repeat symbols.
//!
//! It is about 9% larger than zlib level 6 on a typical report (2912 vs 2677
//! bytes on a 9 KB payload) and the same on a realistic one (656 vs 649).
//! That is a fine price for a link that is the same everywhere.
//!
//! The TypeScript CLI carries a port of this exact module
//! (`src/deflate.js` in `aeolint/cli`), and a test in each repo pins the
//! encoded bytes of a shared fixture — if the two ever drift, the tests say
//! so.

/// Length codes 257..=285: the base length for each code.
const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
    131, 163, 195, 227, 258,
];

/// Extra bits for each length code.
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];

/// Distance codes 0..=29: the base distance for each code.
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025,
    1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];

/// Extra bits for each distance code.
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
    13, 13,
];

/// The order the code-length code lengths are written in (RFC 1951 §3.2.7).
const CLEN_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// The length code for a match length.
fn length_code(len: u16) -> usize {
    for i in (0..29).rev() {
        if len >= LENGTH_BASE[i] {
            return i;
        }
    }
    0
}

/// The distance code for a match distance.
fn dist_code(dist: u16) -> usize {
    for i in (0..30).rev() {
        if dist >= DIST_BASE[i] {
            return i;
        }
    }
    0
}

/// A bit writer for DEFLATE.
///
/// DEFLATE mixes two bit orders, and getting them mixed up is the classic
/// way to produce a stream that no inflater accepts:
///
/// - **Header fields and extra bits** go out **least-significant bit
///   first** — the bit field is written backwards, low bit at the bottom.
/// - **Huffman codes** go out **most-significant bit first** — the code is a
///   binary number written the way you would write it down.
struct BitWriter {
    bytes: Vec<u8>,
    acc: u32,
    bit: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            acc: 0,
            bit: 0,
        }
    }

    /// Write `n` bits of `value`, least-significant bit first.
    fn write(&mut self, value: u32, n: u32) {
        self.acc |= (value & ((1u32 << n) - 1)) << self.bit;
        self.bit += n;
        while self.bit >= 8 {
            self.bytes.push((self.acc & 0xff) as u8);
            self.acc >>= 8;
            self.bit -= 8;
        }
    }

    /// Write a Huffman code, most-significant bit first.
    fn write_code(&mut self, code: u32, n: u32) {
        for i in (0..n).rev() {
            self.acc |= ((code >> i) & 1) << self.bit;
            self.bit += 1;
            if self.bit >= 8 {
                self.bytes.push((self.acc & 0xff) as u8);
                self.acc >>= 8;
                self.bit -= 8;
            }
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bit > 0 {
            self.bytes.push((self.acc & 0xff) as u8);
            self.acc = 0;
            self.bit = 0;
        }
        self.bytes
    }
}

/// A node of the Huffman tree: either a leaf (a symbol) or a branch.
#[derive(Clone)]
struct Node {
    freq: u32,
    sym: i32,
    left: Option<usize>,
    right: Option<usize>,
}

/// A canonical Huffman code: the code lengths and the codes themselves.
struct Huffman {
    lengths: Vec<u8>,
    codes: Vec<u32>,
}

/// Build a canonical Huffman code from symbol frequencies.
///
/// Canonical means the codes are assigned by symbol order within each length
/// — which is what makes the encoding decodable from the code lengths alone.
fn huffman(freqs: &[u32], max_bits: u32) -> Huffman {
    let n = freqs.len();
    let mut lengths = vec![0u8; n];
    let mut codes = vec![0u32; n];

    let mut used: Vec<usize> = (0..n).filter(|&i| freqs[i] > 0).collect();

    if used.is_empty() {
        return Huffman { lengths, codes };
    }

    // A single symbol still needs one bit, or the decoder cannot read it.
    if used.len() == 1 {
        lengths[used[0]] = 1;
        return Huffman { lengths, codes };
    }

    // The classic two-queue construction: keep the leaves sorted, and merge
    // the two smallest at a time. The tie-break on the symbol keeps the tree
    // — and therefore the codes — deterministic.
    used.sort_by_key(|&i| (freqs[i], i as u32));

    let mut nodes: Vec<Node> = used
        .iter()
        .map(|&sym| Node {
            freq: freqs[sym],
            sym: sym as i32,
            left: None,
            right: None,
        })
        .collect();

    // `queue` holds the leaves in order; `merged` holds the internal nodes.
    let mut queue: Vec<usize> = (0..nodes.len()).collect();
    let mut merged: Vec<usize> = Vec::new();

    while queue.len() + merged.len() > 1 {
        let a = pop_min(&mut queue, &mut merged, &nodes);
        let b = pop_min(&mut queue, &mut merged, &nodes);
        nodes.push(Node {
            freq: nodes[a].freq + nodes[b].freq,
            sym: -1,
            left: Some(a),
            right: Some(b),
        });
        merged.push(nodes.len() - 1);
    }

    let root = if !queue.is_empty() {
        queue[0]
    } else {
        merged[0]
    };

    fn assign(nodes: &[Node], node: usize, depth: u32, lengths: &mut [u8]) {
        if nodes[node].sym >= 0 {
            lengths[nodes[node].sym as usize] = depth.max(1) as u8;
            return;
        }
        let (left, right) = (nodes[node].left.unwrap(), nodes[node].right.unwrap());
        assign(nodes, left, depth + 1, lengths);
        assign(nodes, right, depth + 1, lengths);
    }
    assign(&nodes, root, 0, &mut lengths);

    // An over-long code means the tree is not a valid prefix code. For report
    // payloads this never happens (a couple of dozen distinct symbols at
    // most), so failing loudly beats silently emitting a broken stream.
    for &len in &lengths {
        if len as u32 > max_bits {
            // A report payload with this many distinct symbols would need a
            // deeper tree than DEFLATE allows. Report it rather than emit a
            // stream no inflater can read.
            panic!("huffman code too long: {len} bits (max {max_bits})");
        }
    }

    // Canonical code assignment (RFC 1951 §3.2.2).
    let mut bl_count = vec![0u32; max_bits as usize + 1];
    for &len in &lengths {
        if len > 0 {
            bl_count[len as usize] += 1;
        }
    }
    let mut next_code = vec![0u32; max_bits as usize + 1];
    let mut code = 0u32;
    for bits in 1..=max_bits as usize {
        code = (code + bl_count[bits - 1]) << 1;
        next_code[bits] = code;
    }
    for i in 0..n {
        if lengths[i] > 0 {
            codes[i] = next_code[lengths[i] as usize];
            next_code[lengths[i] as usize] += 1;
        }
    }

    Huffman { lengths, codes }
}

/// Take the smallest node, preferring the leaves (which are already sorted).
fn pop_min(queue: &mut Vec<usize>, merged: &mut Vec<usize>, nodes: &[Node]) -> usize {
    if queue.is_empty() {
        return merged.remove(0);
    }
    if merged.is_empty() {
        return queue.remove(0);
    }
    if nodes[queue[0]].freq <= nodes[merged[0]].freq {
        queue.remove(0)
    } else {
        merged.remove(0)
    }
}

/// One token of the LZ77 stream: either a literal byte or a match.
enum Token {
    Literal(u8),
    Match {
        len: u16,
        dist: u16,
        lc: usize,
        dc: usize,
    },
}

/// Compress bytes into a raw DEFLATE stream.
///
/// The output is a function of the input bytes alone — same input, same
/// output, on every platform and every version of this crate.
pub fn deflate_raw(data: &[u8]) -> Vec<u8> {
    let max_chain = 128usize;
    let nice_len = 258usize;

    const HASH_BITS: usize = 15;
    const HASH_SIZE: usize = 1 << HASH_BITS;
    // `head` is the most recent position of each 3-byte prefix;
    // `prev` is the previous position with the same prefix — the hash chain.
    let mut head: Vec<i32> = vec![-1; HASH_SIZE];
    let mut prev: Vec<i32> = vec![-1; data.len()];

    let hash_at = |data: &[u8], i: usize| -> usize {
        (((data[i] as usize) << 10) ^ ((data[i + 1] as usize) << 5) ^ (data[i + 2] as usize))
            & (HASH_SIZE - 1)
    };

    // The token stream: literals are bytes, matches carry a length and a distance.
    let mut lit_freq = vec![0u32; 286];
    let mut dist_freq = vec![0u32; 30];
    let mut tokens: Vec<Token> = Vec::new();

    let mut i = 0usize;
    while i < data.len() {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;

        if i + 3 <= data.len() {
            let h = hash_at(data, i);
            let mut cand = head[h];
            let mut chain = 0usize;
            while cand >= 0 && chain < max_chain {
                let dist = i - cand as usize;
                if dist > 32768 {
                    break;
                }
                let max = 258.min(data.len() - i);
                let mut len = 0usize;
                while len < max && data[cand as usize + len] == data[i + len] {
                    len += 1;
                }
                if len > best_len {
                    best_len = len;
                    best_dist = dist;
                    if len >= nice_len {
                        break;
                    }
                }
                cand = prev[cand as usize];
                chain += 1;
            }
        }

        if best_len >= 3 {
            let lc = length_code(best_len as u16);
            let dc = dist_code(best_dist as u16);
            tokens.push(Token::Match {
                len: best_len as u16,
                dist: best_dist as u16,
                lc,
                dc,
            });
            lit_freq[257 + lc] += 1;
            dist_freq[dc] += 1;
            for k in 0..best_len {
                if i + k + 3 <= data.len() {
                    let h = hash_at(data, i + k);
                    prev[i + k] = head[h];
                    head[h] = (i + k) as i32;
                }
            }
            i += best_len;
        } else {
            tokens.push(Token::Literal(data[i]));
            lit_freq[data[i] as usize] += 1;
            if i + 3 <= data.len() {
                let h = hash_at(data, i);
                prev[i] = head[h];
                head[h] = i as i32;
            }
            i += 1;
        }
    }
    // The end-of-block symbol.
    lit_freq[256] += 1;

    // ---- the dynamic-Huffman header ----
    let lit_tree = huffman(&lit_freq, 15);
    let dist_tree = huffman(&dist_freq, 15);

    let mut hlit = 286usize;
    while hlit > 257 && lit_tree.lengths[hlit - 1] == 0 {
        hlit -= 1;
    }
    let mut hdist = 30usize;
    while hdist > 1 && dist_tree.lengths[hdist - 1] == 0 {
        hdist -= 1;
    }

    // The code lengths of both trees, run-length coded with symbols 16/17/18.
    let mut all_lens: Vec<u8> = Vec::with_capacity(hlit + hdist);
    all_lens.extend_from_slice(&lit_tree.lengths[..hlit]);
    all_lens.extend_from_slice(&dist_tree.lengths[..hdist]);

    let mut cl_freq = vec![0u32; 19];
    let mut cl_symbols: Vec<(u8, u8)> = Vec::new();
    let mut k = 0usize;
    while k < all_lens.len() {
        let value = all_lens[k];
        let mut run = 1usize;
        while k + run < all_lens.len() && all_lens[k + run] == value {
            run += 1;
        }

        if value == 0 {
            // 18 repeats a zero 11-138 times, 17 repeats a zero 3-10 times.
            while run >= 11 {
                let r = 138.min(run);
                cl_symbols.push((18, (r - 11) as u8));
                cl_freq[18] += 1;
                run -= r;
                k += r;
            }
            while run >= 3 {
                let r = 10.min(run);
                cl_symbols.push((17, (r - 3) as u8));
                cl_freq[17] += 1;
                run -= r;
                k += r;
            }
            while run > 0 {
                cl_symbols.push((0, 0));
                cl_freq[0] += 1;
                run -= 1;
                k += 1;
            }
        } else {
            // A literal code length, then 16 repeats the previous length 3-6 times.
            cl_symbols.push((value, 0));
            cl_freq[value as usize] += 1;
            run -= 1;
            k += 1;
            while run >= 3 {
                let r = 6.min(run);
                cl_symbols.push((16, (r - 3) as u8));
                cl_freq[16] += 1;
                run -= r;
                k += r;
            }
            while run > 0 {
                cl_symbols.push((value, 0));
                cl_freq[value as usize] += 1;
                run -= 1;
                k += 1;
            }
        }
    }

    let cl_tree = huffman(&cl_freq, 7);
    let mut hclen = 19usize;
    while hclen > 4 && cl_tree.lengths[CLEN_ORDER[hclen - 1]] == 0 {
        hclen -= 1;
    }

    let mut bw = BitWriter::new();
    bw.write(1, 1); // BFINAL
    bw.write(2, 2); // BTYPE = dynamic Huffman
    bw.write((hlit - 257) as u32, 5);
    bw.write((hdist - 1) as u32, 5);
    bw.write((hclen - 4) as u32, 4);
    // The code-length array is a plain bit field, not a Huffman code: it goes
    // out least-significant-bit first, like every other header field.
    for &idx in CLEN_ORDER.iter().take(hclen) {
        bw.write(cl_tree.lengths[idx] as u32, 3);
    }
    for &(sym, extra) in &cl_symbols {
        bw.write_code(cl_tree.codes[sym as usize], cl_tree.lengths[sym as usize] as u32);
        match sym {
            16 => bw.write(extra as u32, 2),
            17 => bw.write(extra as u32, 3),
            18 => bw.write(extra as u32, 7),
            _ => {}
        }
    }

    // ---- the data ----
    for token in &tokens {
        match token {
            Token::Literal(byte) => {
                let s = *byte as usize;
                bw.write_code(lit_tree.codes[s], lit_tree.lengths[s] as u32);
            }
            Token::Match { len, dist, lc, dc } => {
                bw.write_code(lit_tree.codes[257 + lc], lit_tree.lengths[257 + lc] as u32);
                bw.write(
                    (*len - LENGTH_BASE[*lc]) as u32,
                    LENGTH_EXTRA[*lc] as u32,
                );
                bw.write_code(dist_tree.codes[*dc], dist_tree.lengths[*dc] as u32);
                bw.write((*dist - DIST_BASE[*dc]) as u32, DIST_EXTRA[*dc] as u32);
            }
        }
    }
    bw.write_code(lit_tree.codes[256], lit_tree.lengths[256] as u32);

    bw.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The TypeScript CLI has the same encoder; these bytes are pinned in
    /// both repos so a drift between the two shows up as a failing test.
    #[test]
    fn a_known_payload_compresses_to_known_bytes() {
        let json = br#"{"target":"https://example.com/","score":84,"grade":"B"}"#;
        let out = deflate_raw(json);
        assert_eq!(out.len(), 61);
        assert_eq!(
            out,
            vec![
                0x0d, 0xc6, 0x31, 0x0a, 0xc0, 0x20, 0x0c, 0x05, 0xd0, 0xbb, 0xfc, 0x59, 0x9a, 0xa5,
                0x43, 0xc9, 0xd8, 0x9b, 0x04, 0x1b, 0xec, 0xa0, 0x28, 0x31, 0x83, 0x20, 0xde, 0x5d,
                0xb7, 0x37, 0xe1, 0x62, 0x49, 0x1d, 0x8c, 0xdf, 0xbd, 0x75, 0x26, 0xd2, 0x21, 0xa5,
                0x65, 0xbd, 0x62, 0x2d, 0x84, 0x80, 0x1e, 0xab, 0x29, 0xf8, 0xb9, 0x03, 0x92, 0xc9,
                0x77, 0x88, 0x17, 0x6b, 0x03,
            ]
        );
    }
}
