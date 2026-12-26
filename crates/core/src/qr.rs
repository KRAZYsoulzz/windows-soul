//! Pure-Rust ISO/IEC 18004 QR code matrix encoder (Byte mode, ECC Level M, Versions 1–6).
//! Zero external crates; renders cleanly via Direct2D rectangles for Soul Beam LAN pairing.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrMatrix {
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrMatrix {
    #[inline]
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }
}

struct VerSpec {
    version: usize,
    size: usize,
    /// Data capacity in bytes for Byte mode (accounting for 4-bit mode + 8-bit count + 4-bit terminator overhead).
    max_bytes: usize,
    total_data_cw: usize,
    ec_per_block: usize,
    blocks: usize,
    align: Option<usize>,
}

// ISO/IEC 18004 Table 9 — ECC Level M for Versions 1..=6.
const SPECS: &[VerSpec] = &[
    VerSpec { version: 1, size: 21, max_bytes: 14, total_data_cw: 16, ec_per_block: 10, blocks: 1, align: None },
    VerSpec { version: 2, size: 25, max_bytes: 26, total_data_cw: 28, ec_per_block: 16, blocks: 1, align: Some(18) },
    VerSpec { version: 3, size: 29, max_bytes: 42, total_data_cw: 44, ec_per_block: 26, blocks: 1, align: Some(22) },
    VerSpec { version: 4, size: 33, max_bytes: 62, total_data_cw: 64, ec_per_block: 18, blocks: 2, align: Some(26) },
    VerSpec { version: 5, size: 37, max_bytes: 84, total_data_cw: 86, ec_per_block: 24, blocks: 2, align: Some(30) },
    VerSpec { version: 6, size: 41, max_bytes: 106, total_data_cw: 108, ec_per_block: 16, blocks: 4, align: Some(34) },
];

/// Precomputed ISO/IEC 18004 15-bit BCH format info strings for ECC Level M (00) across Masks 0..=7,
/// already XORed with the standard mask `0x5412`.
const FORMAT_M: [u16; 8] = [0x5412, 0x5125, 0x5E7C, 0x5B4B, 0x45F9, 0x40CE, 0x4F97, 0x4AA0];

/// Encode a UTF-8 string (up to 106 bytes) into a scannable QR code matrix.
pub fn encode(text: &str) -> Option<QrMatrix> {
    let data = text.as_bytes();
    let spec = SPECS.iter().find(|s| data.len() <= s.max_bytes)?;

    // 1. Pack Byte-mode bitstream: 0100 (4 bits) + length (8 bits) + data + terminator + pad bytes.
    let mut bits: Vec<bool> = Vec::with_capacity(spec.total_data_cw * 8);
    push_bits(&mut bits, 0b0100, 4);
    push_bits(&mut bits, data.len() as u32, 8);
    for &b in data {
        push_bits(&mut bits, b as u32, 8);
    }
    let cap_bits = spec.total_data_cw * 8;
    let term = (cap_bits - bits.len()).min(4);
    push_bits(&mut bits, 0, term);
    while !bits.len().is_multiple_of(8) {
        bits.push(false);
    }
    let mut cw = Vec::with_capacity(spec.total_data_cw);
    for chunk in bits.as_chunks::<8>().0 {
        let mut v = 0u8;
        for &b in chunk {
            v = (v << 1) | u8::from(b);
        }
        cw.push(v);
    }
    let mut pad_idx = 0;
    while cw.len() < spec.total_data_cw {
        cw.push(if pad_idx % 2 == 0 { 0xEC } else { 0x11 });
        pad_idx += 1;
    }

    // 2. Split into blocks, compute Reed-Solomon ECC codewords, and interleave.
    let block_data = spec.total_data_cw / spec.blocks;
    let mut data_blocks: Vec<&[u8]> = Vec::with_capacity(spec.blocks);
    let mut ec_blocks: Vec<Vec<u8>> = Vec::with_capacity(spec.blocks);
    let gen = rs_generator(spec.ec_per_block);
    for b in 0..spec.blocks {
        let slice = &cw[b * block_data..(b + 1) * block_data];
        data_blocks.push(slice);
        ec_blocks.push(rs_remainder(slice, &gen));
    }

    let mut final_cw = Vec::with_capacity(spec.total_data_cw + spec.ec_per_block * spec.blocks);
    for i in 0..block_data {
        for blk in &data_blocks {
            final_cw.push(blk[i]);
        }
    }
    for i in 0..spec.ec_per_block {
        for blk in &ec_blocks {
            final_cw.push(blk[i]);
        }
    }

    // 3. Lay down function patterns on a base grid + reserved mask.
    let n = spec.size;
    let mut base = vec![false; n * n];
    let mut func = vec![false; n * n];
    place_finder(&mut base, &mut func, n, 0, 0);
    place_finder(&mut base, &mut func, n, n - 7, 0);
    place_finder(&mut base, &mut func, n, 0, n - 7);
    if let Some(a) = spec.align {
        place_alignment(&mut base, &mut func, n, a, a);
    }
    // Timing patterns
    for i in 8..n - 8 {
        set(&mut base, &mut func, n, i, 6, i % 2 == 0);
        set(&mut base, &mut func, n, 6, i, i % 2 == 0);
    }
    // Dark module + reserve format info strips
    set(&mut base, &mut func, n, 8, 4 * spec.version + 9, true);
    reserve_format(&mut func, n);

    // 4. Zig-zag data placement.
    let mut bit_idx = 0usize;
    let total_bits = final_cw.len() * 8;
    let mut col = n as isize - 1;
    let mut upward = true;
    while col > 0 {
        if col == 6 {
            col -= 1;
        }
        for step in 0..n {
            let y = if upward { n - 1 - step } else { step };
            for dx in [0isize, -1] {
                let x = (col + dx) as usize;
                if !func[y * n + x] {
                    let bit = if bit_idx < total_bits { ((final_cw[bit_idx / 8] >> (7 - (bit_idx % 8))) & 1) != 0 } else { false };
                    base[y * n + x] = bit;
                    bit_idx += 1;
                }
            }
        }
        col -= 2;
        upward = !upward;
    }

    // 5. Evaluate all 8 masks and pick the lowest-penalty ISO pattern.
    let mut best_modules = Vec::new();
    let mut best_penalty = u32::MAX;
    for (mask, &fmt_bits) in FORMAT_M.iter().enumerate() {
        let mut grid = base.clone();
        for y in 0..n {
            for x in 0..n {
                if !func[y * n + x] && mask_bit(mask, x, y) {
                    grid[y * n + x] = !grid[y * n + x];
                }
            }
        }
        write_format(&mut grid, n, fmt_bits);
        let p = penalty(&grid, n);
        if p < best_penalty {
            best_penalty = p;
            best_modules = grid;
        }
    }

    Some(QrMatrix { size: n, modules: best_modules })
}

fn push_bits(out: &mut Vec<bool>, val: u32, count: usize) {
    for i in (0..count).rev() {
        out.push(((val >> i) & 1) != 0);
    }
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D; // x^8 + x^4 + x^3 + x^2 + 1 (0x11D)
        }
        b >>= 1;
    }
    p
}

fn rs_generator(degree: usize) -> Vec<u8> {
    let mut g = vec![0u8; degree];
    g[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            g[j] = gf_mul(g[j], root);
            if j + 1 < degree {
                g[j] ^= g[j + 1];
            }
        }
        root = gf_mul(root, 2);
    }
    g
}

fn rs_remainder(data: &[u8], gen: &[u8]) -> Vec<u8> {
    let mut rem = vec![0u8; gen.len()];
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        *rem.last_mut().unwrap() = 0;
        for (r, &g) in rem.iter_mut().zip(gen.iter()) {
            *r ^= gf_mul(g, factor);
        }
    }
    rem
}

fn set(grid: &mut [bool], func: &mut [bool], n: usize, x: usize, y: usize, dark: bool) {
    grid[y * n + x] = dark;
    func[y * n + x] = true;
}

fn place_finder(grid: &mut [bool], func: &mut [bool], n: usize, ox: usize, oy: usize) {
    for dy in -1isize..=7 {
        for dx in -1isize..=7 {
            let (x, y) = (ox as isize + dx, oy as isize + dy);
            if x < 0 || y < 0 || x >= n as isize || y >= n as isize {
                continue;
            }
            let dark = if !(0..=6).contains(&dx) || !(0..=6).contains(&dy) { false } else { dx == 0 || dx == 6 || dy == 0 || dy == 6 || ((2..=4).contains(&dx) && (2..=4).contains(&dy)) };
            set(grid, func, n, x as usize, y as usize, dark);
        }
    }
}

fn place_alignment(grid: &mut [bool], func: &mut [bool], n: usize, cx: usize, cy: usize) {
    for dy in -2isize..=2 {
        for dx in -2isize..=2 {
            let d = dx.abs().max(dy.abs());
            set(grid, func, n, (cx as isize + dx) as usize, (cy as isize + dy) as usize, d != 1);
        }
    }
}

fn reserve_format(func: &mut [bool], n: usize) {
    for i in 0..9 {
        if i != 6 {
            func[8 * n + i] = true;
            func[i * n + 8] = true;
        }
    }
    for i in 0..8 {
        func[8 * n + (n - 1 - i)] = true;
    }
    for i in 0..7 {
        func[(n - 1 - i) * n + 8] = true;
    }
}

fn write_format(grid: &mut [bool], n: usize, bits: u16) {
    let bit = |i: usize| ((bits >> i) & 1) != 0;
    // Strip 1: around top-left finder
    let coords1: [(usize, usize); 15] = [(8, 0), (8, 1), (8, 2), (8, 3), (8, 4), (8, 5), (8, 7), (8, 8), (7, 8), (5, 8), (4, 8), (3, 8), (2, 8), (1, 8), (0, 8)];
    for (i, &(x, y)) in coords1.iter().enumerate() {
        grid[y * n + x] = bit(i);
    }
    // Strip 2: bottom-left vertical & top-right horizontal
    for i in 0..7 {
        grid[(n - 1 - i) * n + 8] = bit(14 - i);
    }
    for i in 0..8 {
        grid[8 * n + (n - 8 + i)] = bit(7 - i);
    }
}

fn mask_bit(mask: usize, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y).is_multiple_of(2),
        1 => y.is_multiple_of(2),
        2 => x.is_multiple_of(3),
        3 => (x + y).is_multiple_of(3),
        4 => ((y / 2) + (x / 3)).is_multiple_of(2),
        5 => ((x * y) % 2) + ((x * y) % 3) == 0,
        6 => (((x * y) % 2) + ((x * y) % 3)).is_multiple_of(2),
        _ => (((x + y) % 2) + ((x * y) % 3)).is_multiple_of(2),
    }
}

fn penalty(grid: &[bool], n: usize) -> u32 {
    let mut score = 0u32;
    // N1: 5+ same-color runs in rows & columns
    for y in 0..n {
        let mut run = 1u32;
        for x in 1..n {
            if grid[y * n + x] == grid[y * n + x - 1] {
                run += 1;
            } else {
                if run >= 5 {
                    score += run - 2;
                }
                run = 1;
            }
        }
        if run >= 5 {
            score += run - 2;
        }
    }
    for x in 0..n {
        let mut run = 1u32;
        for y in 1..n {
            if grid[y * n + x] == grid[(y - 1) * n + x] {
                run += 1;
            } else {
                if run >= 5 {
                    score += run - 2;
                }
                run = 1;
            }
        }
        if run >= 5 {
            score += run - 2;
        }
    }
    // N2: 2x2 solid blocks
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            let c = grid[y * n + x];
            if c == grid[y * n + x + 1] && c == grid[(y + 1) * n + x] && c == grid[(y + 1) * n + x + 1] {
                score += 3;
            }
        }
    }
    // N4: dark/light balance
    let dark = grid.iter().filter(|&&b| b).count();
    let pct = (dark * 100) / (n * n);
    let diff = pct.abs_diff(50) / 5;
    score + (diff as u32) * 10
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_lan_beam_url_with_valid_finders_and_timing() {
        let qr = encode("http://192.168.1.42:54321/?t=A9X3K2").expect("qr matrix");
        assert_eq!(qr.size, 29); // Version 3 (35 bytes <= 42)
                                 // Top-left finder corners and center 3x3
        assert!(qr.get(0, 0) && qr.get(6, 0) && qr.get(0, 6) && qr.get(6, 6));
        assert!(!qr.get(1, 1) && qr.get(3, 3));
        // Timing pattern alternates along row 6
        assert!(qr.get(8, 6) && !qr.get(9, 6) && qr.get(10, 6));
        // Dark module at (8, 4*3 + 9) = (8, 21)
        assert!(qr.get(8, 21));
    }

    #[test]
    fn selects_expected_versions_by_length() {
        assert_eq!(encode("hi").unwrap().size, 21);
        assert_eq!(encode(&"a".repeat(20)).unwrap().size, 25);
        assert_eq!(encode(&"a".repeat(50)).unwrap().size, 33);
        assert_eq!(encode(&"a".repeat(100)).unwrap().size, 41);
        assert!(encode(&"a".repeat(120)).is_none());
    }
}
