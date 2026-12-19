use crate::encoders::retail::clean_digits;

/// 4-state or height-modulated bar representation.
/// Normalized vertical coordinates in [0.0, 1.0]:
/// - Full (F):      top = 0.000, bottom = 1.000
/// - Ascender (A):  top = 0.000, bottom = 0.625
/// - Descender (D): top = 0.375, bottom = 1.000
/// - Tracker (T):   top = 0.375, bottom = 0.625
/// - USPS Short:    top = 0.500, bottom = 1.000
#[derive(Debug, Clone, Copy)]
pub enum PostalBar {
    Full,
    Ascender,
    Descender,
    Tracker,
    ShortBottom,
}

impl PostalBar {
    pub fn y_span(self) -> (f64, f64) {
        match self {
            PostalBar::Full => (0.0, 1.0),
            PostalBar::Ascender => (0.0, 0.625),
            PostalBar::Descender => (0.375, 1.0),
            PostalBar::Tracker => (0.375, 0.625),
            PostalBar::ShortBottom => (0.52, 1.0),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PostalEncoded {
    pub bars: Vec<PostalBar>,
    pub bar_width_mm: f64,
    pub pitch_mm: f64,
    pub nominal_height_mm: f64,
    pub normalized: String,
    pub warning: Option<String>,
}

// RM4SCC & KIX 6x6 table:
// Row (top parity: 4-bar ascender bits with weights 4,2,1,0):
// 1: 0011, 2: 0101, 3: 0110, 4: 1001, 5: 1010, 6(0): 1100
const RM_CHARS: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const RM_TOP_BITS: [[u8; 4]; 6] = [
    [1, 1, 0, 0], // value 0 (row 6)
    [0, 0, 1, 1], // value 1
    [0, 1, 0, 1], // value 2
    [0, 1, 1, 0], // value 3
    [1, 0, 0, 1], // value 4
    [1, 0, 1, 0], // value 5
];

fn rm_char_coords(idx: usize) -> (usize, usize) {
    // Standard RM4SCC 6x6 grid (row 1..=6 -> mod 6, col 1..=6 -> mod 6)
    let r = (idx / 6) + 1;
    let c = (idx % 6) + 1;
    (r % 6, c % 6)
}

fn push_rm_symbol(bars: &mut Vec<PostalBar>, top_val: usize, bot_val: usize) {
    let t = RM_TOP_BITS[top_val % 6];
    let b = RM_TOP_BITS[bot_val % 6];
    for i in 0..4 {
        let bar = match (t[i], b[i]) {
            (0, 0) => PostalBar::Tracker,
            (1, 0) => PostalBar::Ascender,
            (0, 1) => PostalBar::Descender,
            _ => PostalBar::Full,
        };
        bars.push(bar);
    }
}

pub fn encode_rm4scc(raw: &str) -> Result<PostalEncoded, String> {
    let cleaned: String = raw
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if cleaned.is_empty() {
        return Err("RM4SCC requires alphanumeric postcode/data (0-9, A-Z)".into());
    }

    let mut coords = Vec::with_capacity(cleaned.len());
    for b in cleaned.bytes() {
        let Some(idx) = RM_CHARS.iter().position(|&c| c == b) else {
            return Err(format!("Invalid RM4SCC character '{}' (allowed: 0-9, A-Z)", b as char));
        };
        coords.push(rm_char_coords(idx));
    }

    let mut bars = Vec::with_capacity(coords.len() * 4 + 6);
    bars.push(PostalBar::Ascender); // Start bar
    let mut sum_t = 0usize;
    let mut sum_b = 0usize;
    for &(t, b) in &coords {
        push_rm_symbol(&mut bars, t, b);
        sum_t += t;
        sum_b += b;
    }
    push_rm_symbol(&mut bars, sum_t % 6, sum_b % 6); // Checksum
    bars.push(PostalBar::Full); // Stop bar

    Ok(PostalEncoded {
        bars,
        bar_width_mm: 0.50,
        pitch_mm: 1.15,
        nominal_height_mm: 5.2,
        normalized: cleaned,
        warning: None,
    })
}

pub fn encode_kix(raw: &str) -> Result<PostalEncoded, String> {
    let cleaned: String = raw
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if cleaned.is_empty() {
        return Err("KIX Code requires alphanumeric data (0-9, A-Z)".into());
    }

    let mut bars = Vec::with_capacity(cleaned.len() * 4);
    for b in cleaned.bytes() {
        let Some(idx) = RM_CHARS.iter().position(|&c| c == b) else {
            return Err(format!("Invalid KIX character '{}' (allowed: 0-9, A-Z)", b as char));
        };
        let (t, bo) = rm_char_coords(idx);
        push_rm_symbol(&mut bars, t, bo);
    }

    Ok(PostalEncoded {
        bars,
        bar_width_mm: 0.50,
        pitch_mm: 1.15,
        nominal_height_mm: 5.2,
        normalized: cleaned,
        warning: None,
    })
}

// USPS POSTNET & PLANET
const POSTNET_WEIGHTS: [[u8; 5]; 10] = [
    [1, 1, 0, 0, 0], // 0
    [0, 0, 0, 1, 1], // 1
    [0, 0, 1, 0, 1], // 2
    [0, 0, 1, 1, 0], // 3
    [0, 1, 0, 0, 1], // 4
    [0, 1, 0, 1, 0], // 5
    [0, 1, 1, 0, 0], // 6
    [1, 0, 0, 0, 1], // 7
    [1, 0, 0, 1, 0], // 8
    [1, 0, 1, 0, 0], // 9
];

pub fn encode_postnet(raw: &str) -> Result<PostalEncoded, String> {
    if raw.chars().any(|c| !c.is_ascii_digit() && c != '-' && c != ' ') {
        return Err("USPS Postnet accepts digits only (5, 9, or 11 digits)".into());
    }
    let d = clean_digits(raw);
    if !matches!(d.len(), 5 | 9 | 11) {
        return Err(format!(
            "USPS Postnet requires 5 (ZIP), 9 (ZIP+4), or 11 (DPBC) digits (got {})",
            d.len()
        ));
    }
    let sum: u32 = d.iter().map(|&x| x as u32).sum();
    let chk = ((10 - (sum % 10)) % 10) as u8;

    let mut bars = Vec::with_capacity((d.len() + 1) * 5 + 2);
    bars.push(PostalBar::Full);
    for &digit in d.iter().chain(std::iter::once(&chk)) {
        for &bit in &POSTNET_WEIGHTS[digit as usize] {
            bars.push(if bit == 1 { PostalBar::Full } else { PostalBar::ShortBottom });
        }
    }
    bars.push(PostalBar::Full);

    let norm: String = d.iter().map(|&b| (b'0' + b) as char).collect();
    Ok(PostalEncoded {
        bars,
        bar_width_mm: 0.50,
        pitch_mm: 1.15,
        nominal_height_mm: 3.3,
        normalized: norm,
        warning: None,
    })
}

pub fn encode_planet(raw: &str) -> Result<PostalEncoded, String> {
    if raw.chars().any(|c| !c.is_ascii_digit() && c != '-' && c != ' ') {
        return Err("USPS Planet accepts digits only (11 or 13 digits)".into());
    }
    let mut d = clean_digits(raw);
    if d.len() == 12 || d.len() == 14 {
        // Strip provided check digit and recompute/validate
        let body_len = d.len() - 1;
        let sum: u32 = d[..body_len].iter().map(|&x| x as u32).sum();
        let exp = ((10 - (sum % 10)) % 10) as u8;
        if d[body_len] != exp {
            return Err(format!("Invalid USPS Planet check digit: got {}, expected {}", d[body_len], exp));
        }
        d.truncate(body_len);
    }
    if !matches!(d.len(), 11 | 13) {
        return Err(format!("USPS Planet requires 11 or 13 digits (got {})", d.len()));
    }

    let sum: u32 = d.iter().map(|&x| x as u32).sum();
    let chk = ((10 - (sum % 10)) % 10) as u8;

    let mut bars = Vec::with_capacity((d.len() + 1) * 5 + 2);
    bars.push(PostalBar::Full);
    for &digit in d.iter().chain(std::iter::once(&chk)) {
        for &bit in &POSTNET_WEIGHTS[digit as usize] {
            // Planet is inverse of Postnet
            bars.push(if bit == 0 { PostalBar::Full } else { PostalBar::ShortBottom });
        }
    }
    bars.push(PostalBar::Full);

    let norm: String = d.iter().map(|&b| (b'0' + b) as char).collect();
    Ok(PostalEncoded {
        bars,
        bar_width_mm: 0.50,
        pitch_mm: 1.15,
        nominal_height_mm: 3.3,
        normalized: norm,
        warning: None,
    })
}

// Australian Post 4-state Customer Barcodes
// Bar values: 0 = H(Full)=00, 1 = A(Ascender)=01, 2 = D(Descender)=10, 3 = T(Tracker)=11
fn aus_val_to_bar(v: u8) -> PostalBar {
    match v & 3 {
        0 => PostalBar::Full,
        1 => PostalBar::Ascender,
        2 => PostalBar::Descender,
        _ => PostalBar::Tracker,
    }
}

// N-table for digits 0..9 -> 2 bars (values in 0..=3)
const AUS_N_TABLE: [[u8; 2]; 10] = [
    [0, 0], // 0: HH
    [0, 1], // 1: HA
    [0, 2], // 2: HD
    [1, 0], // 3: AH
    [1, 1], // 4: AA
    [1, 2], // 5: AD
    [2, 0], // 6: DH
    [2, 1], // 7: DA
    [2, 2], // 8: DD
    [3, 0], // 9: TH
];

fn aus_gf64_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..6 {
        if (b & 1) != 0 {
            p ^= a;
        }
        let carry = (a & 0x20) != 0;
        a = (a << 1) & 0x3F;
        if carry {
            a ^= 0x03; // x^6 + x + 1
        }
        b >>= 1;
    }
    p
}

fn aus_rs_parity(triplets: &[u8]) -> [u8; 4] {
    // Generator g(x) = (x + 2)(x + 4)(x + 8)(x + 16) in GF(64) with poly x^6 + x + 1:
    // g(x) = x^4 + 30 x^3 + 22 x^2 + 4 x + 48 (roots 2^1..2^4 -> 2,4,8,16)
    let mut g = [1u8, 0, 0, 0, 0];
    let roots = [2u8, 4, 8, 16];
    let mut deg = 0usize;
    for &r in &roots {
        for j in (1..=deg + 1).rev() {
            g[j] = g[j] ^ aus_gf64_mul(g[j - 1], r);
        }
        deg += 1;
    }
    // g[0]=1, g[1..=4] coefficients
    let mut reg = [0u8; 4];
    for &sym in triplets {
        let fb = sym ^ reg[0];
        reg[0] = reg[1] ^ aus_gf64_mul(fb, g[1]);
        reg[1] = reg[2] ^ aus_gf64_mul(fb, g[2]);
        reg[2] = reg[3] ^ aus_gf64_mul(fb, g[3]);
        reg[3] = aus_gf64_mul(fb, g[4]);
    }
    reg
}

pub fn encode_australian_post(raw: &str) -> Result<PostalEncoded, String> {
    let s = raw.trim().replace([' ', '-'], "");
    if s.len() < 10 || !s[..10].chars().all(|c| c.is_ascii_digit()) {
        return Err("Australian Post requires 2-digit FCC (11, 45, 59, or 62) + 8-digit DPID (+ optional customer info)".into());
    }
    let fcc = &s[0..2];
    let dpid = &s[2..10];
    let cust = &s[10..];

    let target_data_bars: usize = match fcc {
        "11" | "45" | "87" | "92" => {
            if !cust.is_empty() {
                return Err(format!("FCC {} accepts 8-digit DPID only (no extra customer info)", fcc));
            }
            20 // 4 (FCC) + 16 (DPID) = 20 data bars + 1 filler -> 21? Wait: 37 total = 2 start + 20 data + 12 RS + 1? Wait: 2+4+16+12+2 = 36 + 1 filler = 37 bars!
        }
        "59" => 35, // 2 start + 35 (4 FCC + 16 DPID + 15 cust) + 12 RS + 1 filler? 2+36+12+2 = 52 -> 36 bars (7x3? 36/3 = 12 triplets)
        "62" => 50, // 51 bars (17 triplets): 2 + 51 + 12 + 2 = 67!
        _ => return Err("Australian Post FCC must be 11, 45, 59, or 62".into()),
    };

    // Total data+filler bars before RS must be a multiple of 3:
    // 37-bar format: 2 start + 21 (20 + 1 T filler) -> Wait: 2 + 20 + 12 + 1 + 2 = 37; RS encodes 7 triplets (21 bars, padded virtually or 20 bars -> 7 triplets with virtual 0).
    let info_cap = match fcc {
        "11" | "45" | "87" | "92" => 20,
        "59" => 36, // 4 FCC + 16 DPID + 16 customer/filler = 36 (12 triplets) + 12 RS + 4 start/stop = 52!
        "62" => 51, // 4 FCC + 16 DPID + 31 customer/filler = 51 (17 triplets) + 12 RS + 4 start/stop = 67!
        _ => target_data_bars,
    };

    let mut data_bars: Vec<u8> = Vec::with_capacity(info_cap);
    for ch in fcc.chars().chain(dpid.chars()) {
        let pair = AUS_N_TABLE[(ch as u8 - b'0') as usize];
        data_bars.extend_from_slice(&pair);
    }

    if !cust.is_empty() {
        if cust.chars().all(|c| c.is_ascii_digit()) && data_bars.len() + cust.len() * 2 <= info_cap {
            for ch in cust.chars() {
                let pair = AUS_N_TABLE[(ch as u8 - b'0') as usize];
                data_bars.extend_from_slice(&pair);
            }
        } else {
            // C-table (3 bars per char for A-Z, a-z, 0-9, space, #)
            for ch in cust.chars() {
                let code: u8 = match ch {
                    'A'..='Z' => (ch as u8 - b'A') + 2,
                    'a'..='z' => (ch as u8 - b'a') + 28,
                    '0'..='9' => (ch as u8 - b'0') + 54,
                    ' ' => 0,
                    '#' => 1,
                    _ => return Err(format!("Unsupported Australian Post customer char '{}'", ch)),
                };
                if data_bars.len() + 3 > info_cap {
                    return Err("Customer info exceeds capacity for selected Australian Post FCC".into());
                }
                data_bars.push((code >> 4) & 3);
                data_bars.push((code >> 2) & 3);
                data_bars.push(code & 3);
            }
        }
    }

    while data_bars.len() < info_cap {
        data_bars.push(3); // Filler = Tracker (3)
    }

    // Group into 6-bit GF(64) triplets (pad virtual 0 if info_cap == 20)
    let mut padded = data_bars.clone();
    while padded.len() % 3 != 0 {
        padded.push(0);
    }
    let triplets: Vec<u8> = padded
        .chunks(3)
        .map(|c| (c[0] << 4) | (c[1] << 2) | c[2])
        .collect();
    let parity = aus_rs_parity(&triplets);

    let mut bars = Vec::with_capacity(67);
    // Start: Full, Ascender
    bars.push(PostalBar::Full);
    bars.push(PostalBar::Ascender);
    for &v in &data_bars {
        bars.push(aus_val_to_bar(v));
    }
    for &p in &parity {
        bars.push(aus_val_to_bar((p >> 4) & 3));
        bars.push(aus_val_to_bar((p >> 2) & 3));
        bars.push(aus_val_to_bar(p & 3));
    }
    if info_cap == 20 {
        bars.push(PostalBar::Tracker); // 37th bar filler before stop in 37-bar format
    }
    // Stop: Full, Ascender
    bars.push(PostalBar::Full);
    bars.push(PostalBar::Ascender);

    Ok(PostalEncoded {
        bars,
        bar_width_mm: 0.50,
        pitch_mm: 1.12,
        nominal_height_mm: 5.0,
        normalized: s,
        warning: None,
    })
}

// USPS Intelligent Mail (OneCode / IMb) 65-bar 4-state encoder (USPS-B-3200)
fn imb_build_char_table(ones: u32, max_len: usize) -> Vec<u16> {
    let mut table = vec![0u16; max_len];
    let mut lo = 0usize;
    let mut hi = max_len - 1;
    for v in 0u16..8192 {
        if v.count_ones() != ones {
            continue;
        }
        let rev = v.reverse_bits() >> 3;
        if rev < v {
            continue;
        }
        if rev == v {
            table[hi] = v;
            hi = hi.saturating_sub(1);
        } else {
            table[lo] = v;
            lo += 1;
            table[lo] = rev;
            lo += 1;
        }
    }
    table
}

// Official USPS-B-3200 Bar-to-Character mapping (65 bars: (desc_char, desc_bit, asc_char, asc_bit))
const IMB_BAR_MAP: [(u8, u8, u8, u8); 65] = [
    (7, 2, 4, 3), (1, 10, 0, 0), (9, 12, 2, 8), (5, 5, 6, 11), (8, 9, 3, 1),
    (0, 1, 1, 5), (2, 5, 5, 1), (4, 4, 9, 11), (6, 3, 8, 8), (3, 9, 7, 6),
    (5, 11, 1, 4), (8, 5, 2, 12), (9, 10, 0, 2), (7, 1, 6, 7), (3, 6, 4, 9),
    (0, 3, 8, 6), (6, 4, 2, 7), (1, 1, 9, 9), (7, 10, 5, 2), (4, 0, 3, 8),
    (6, 2, 0, 4), (8, 11, 1, 0), (9, 8, 3, 12), (2, 6, 7, 7), (5, 1, 4, 10),
    (1, 12, 6, 9), (7, 3, 8, 7), (5, 8, 9, 7), (4, 6, 2, 10), (3, 4, 0, 5),
    (8, 4, 5, 7), (7, 11, 1, 9), (6, 0, 9, 6), (0, 6, 4, 8), (2, 1, 3, 2),
    (5, 9, 8, 12), (4, 11, 6, 1), (9, 5, 7, 4), (3, 3, 1, 2), (0, 7, 2, 0),
    (1, 3, 4, 1), (6, 10, 3, 5), (8, 3, 9, 4), (2, 11, 5, 6), (0, 8, 7, 12),
    (4, 2, 8, 1), (5, 10, 3, 0), (9, 3, 0, 9), (6, 5, 2, 4), (7, 8, 1, 7),
    (5, 0, 4, 5), (2, 3, 0, 10), (6, 12, 9, 2), (3, 11, 1, 6), (8, 2, 7, 9),
    (5, 4, 0, 11), (1, 11, 2, 2), (9, 1, 4, 12), (8, 3, 6, 6), (7, 0, 3, 7),
    (4, 7, 7, 5), (0, 12, 1, 8), (2, 9, 9, 0), (6, 8, 5, 3), (3, 10, 8, 0),
];

fn imb_crc11(bytes13: &[u8; 13]) -> u16 {
    let gen_poly: u16 = 0x0F35;
    let mut fcs: u16 = 0x07FF;

    // First byte uses bottom 2 bits (102-bit payload in 13 bytes: 2 + 12*8 = 98? Wait: 102 bits = 6 bits in byte 0 + 12*8 = 102!)
    let mut data: u16 = (bytes13[0] as u16) << 5;
    for _ in 2..8 {
        if ((fcs ^ data) & 0x400) != 0 {
            fcs = (fcs << 1) ^ gen_poly;
        } else {
            fcs <<= 1;
        }
        fcs &= 0x7FF;
        data <<= 1;
    }
    for &byte in &bytes13[1..13] {
        let mut d = (byte as u16) << 3;
        for _ in 0..8 {
            if ((fcs ^ d) & 0x400) != 0 {
                fcs = (fcs << 1) ^ gen_poly;
            } else {
                fcs <<= 1;
            }
            fcs &= 0x7FF;
            d <<= 1;
        }
    }
    fcs
}

pub fn encode_usps_onecode(raw: &str) -> Result<PostalEncoded, String> {
    if raw.chars().any(|c| !c.is_ascii_digit() && c != '-' && c != ' ') {
        return Err("USPS OneCode accepts numeric digits only (20, 25, 29, or 31 digits)".into());
    }
    let d = clean_digits(raw);
    if !matches!(d.len(), 20 | 25 | 29 | 31) {
        return Err(format!(
            "USPS OneCode requires 20, 25, 29, or 31 digits (got {})",
            d.len()
        ));
    }
    if d[1] > 4 {
        return Err("USPS OneCode 2nd digit (Barcode ID) must be 0..4".into());
    }

    // Compute Routing code integer using u128
    let routing: u128 = match d.len() {
        20 => 0,
        25 => {
            let z: u128 = d[20..25].iter().fold(0u128, |a, &x| a * 10 + x as u128);
            z + 1
        }
        29 => {
            let z: u128 = d[20..29].iter().fold(0u128, |a, &x| a * 10 + x as u128);
            z + 100_001
        }
        31 => {
            let z: u128 = d[20..31].iter().fold(0u128, |a, &x| a * 10 + x as u128);
            z + 100_010_0001
        }
        _ => 0,
    };

    // Multiply by 10, add d[0], multiply by 5, add d[1], then shift in d[2..20]
    let mut val: u128 = routing * 10 + (d[0] as u128);
    val = val * 5 + (d[1] as u128);
    for &digit in &d[2..20] {
        val = val * 10 + (digit as u128);
    }

    // Extract 13 big-endian bytes (102 bits)
    let mut bytes13 = [0u8; 13];
    let mut tmp = val;
    for i in (0..13).rev() {
        bytes13[i] = (tmp & 0xFF) as u8;
        tmp >>= 8;
    }

    let fcs = imb_crc11(&bytes13);

    // Convert `val` into 10 codewords (J down to A):
    // Codeword J (idx 9): base 636, then I..B (idx 8..=1): base 1365, then A (idx 0): base 659
    let mut cw = [0u16; 10];
    let mut rem = val;
    cw[9] = ((rem % 636) as u16) * 2;
    rem /= 636;
    for idx in (1..=8).rev() {
        cw[idx] = (rem % 1365) as u16;
        rem /= 1365;
    }
    cw[0] = (rem % 659) as u16;
    if (fcs & (1 << 10)) != 0 {
        cw[0] += 659;
    }

    let table5 = imb_build_char_table(5, 1287);
    let table2 = imb_build_char_table(2, 78);

    let mut chars13 = [0u16; 10];
    for i in 0..10 {
        let c = cw[i] as usize;
        let mut bits = if c < 1287 { table5[c] } else { table2[c - 1287] };
        if (fcs & (1 << i)) != 0 {
            bits ^= 0x1FFF;
        }
        chars13[i] = bits;
    }

    let mut bars = Vec::with_capacity(65);
    for &(dc, db, ac, ab) in &IMB_BAR_MAP {
        let desc = (chars13[dc as usize] & (1 << db)) != 0;
        let asc = (chars13[ac as usize] & (1 << ab)) != 0;
        let bar = match (asc, desc) {
            (false, false) => PostalBar::Tracker,
            (true, false) => PostalBar::Ascender,
            (false, true) => PostalBar::Descender,
            (true, true) => PostalBar::Full,
        };
        bars.push(bar);
    }

    let norm: String = d.iter().map(|&b| (b'0' + b) as char).collect();
    Ok(PostalEncoded {
        bars,
        bar_width_mm: 0.50,
        pitch_mm: 1.15,
        nominal_height_mm: 3.68,
        normalized: norm,
        warning: None,
    })
}

// Japan Post 4-State Customer Barcode (20-code fixed frame + Modulo-19 check digit)
const JAPAN_POST_BARS: [[PostalBar; 3]; 19] = [
    [PostalBar::Full, PostalBar::Tracker, PostalBar::Tracker],       // 0
    [PostalBar::Full, PostalBar::Full, PostalBar::Tracker],          // 1
    [PostalBar::Full, PostalBar::Descender, PostalBar::Ascender],    // 2
    [PostalBar::Descender, PostalBar::Full, PostalBar::Ascender],    // 3
    [PostalBar::Full, PostalBar::Ascender, PostalBar::Descender],    // 4
    [PostalBar::Full, PostalBar::Tracker, PostalBar::Full],          // 5
    [PostalBar::Ascender, PostalBar::Full, PostalBar::Descender],    // 6
    [PostalBar::Descender, PostalBar::Tracker, PostalBar::Full],     // 7
    [PostalBar::Descender, PostalBar::Ascender, PostalBar::Full],    // 8
    [PostalBar::Ascender, PostalBar::Descender, PostalBar::Full],    // 9
    [PostalBar::Tracker, PostalBar::Full, PostalBar::Tracker],       // 10 (-)
    [PostalBar::Descender, PostalBar::Ascender, PostalBar::Ascender], // 11 (CC1)
    [PostalBar::Ascender, PostalBar::Descender, PostalBar::Ascender], // 12 (CC2)
    [PostalBar::Ascender, PostalBar::Ascender, PostalBar::Descender], // 13 (CC3)
    [PostalBar::Tracker, PostalBar::Tracker, PostalBar::Full],       // 14 (CC4)
    [PostalBar::Tracker, PostalBar::Full, PostalBar::Ascender],      // 15 (CC5)
    [PostalBar::Tracker, PostalBar::Full, PostalBar::Descender],     // 16 (CC6)
    [PostalBar::Ascender, PostalBar::Full, PostalBar::Tracker],      // 17 (CC7)
    [PostalBar::Descender, PostalBar::Full, PostalBar::Tracker],     // 18 (CC8)
];

pub fn encode_japan_post(raw: &str) -> Result<PostalEncoded, String> {
    let cleaned: String = raw
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if cleaned.is_empty() {
        return Err("Japan Post requires postcode/address characters (0-9, A-Z, '-')".into());
    }

    let mut codes: Vec<usize> = Vec::with_capacity(21);
    for ch in cleaned.chars() {
        match ch {
            '0'..='9' => codes.push((ch as u8 - b'0') as usize),
            '-' => codes.push(10),
            'A'..='J' => {
                codes.push(11);
                codes.push((ch as u8 - b'A') as usize);
            }
            'K'..='T' => {
                codes.push(12);
                codes.push((ch as u8 - b'K') as usize);
            }
            'U'..='Z' => {
                codes.push(13);
                codes.push((ch as u8 - b'U') as usize);
            }
            _ => {
                return Err(format!(
                    "Invalid Japan Post character '{}' (allowed: 0-9, A-Z, '-')",
                    ch
                ))
            }
        }
    }

    if codes.len() > 20 {
        return Err(format!(
            "Japan Post exceeds 20-code capacity (got {} codes; letters A-Z use 2 codes each)",
            codes.len()
        ));
    }
    while codes.len() < 20 {
        codes.push(14); // CC4 pad
    }

    let sum: usize = codes.iter().sum();
    let cd = (19 - (sum % 19)) % 19;
    codes.push(cd);

    let mut bars = Vec::with_capacity(2 + codes.len() * 3 + 2);
    bars.push(PostalBar::Full);
    bars.push(PostalBar::Descender);
    for c in codes {
        bars.extend_from_slice(&JAPAN_POST_BARS[c]);
    }
    bars.push(PostalBar::Descender);
    bars.push(PostalBar::Full);

    Ok(PostalEncoded {
        bars,
        bar_width_mm: 0.60,
        pitch_mm: 1.20,
        nominal_height_mm: 3.6,
        normalized: cleaned,
        warning: None,
    })
}

pub fn fix_postal_data(symbology: &str, raw: &str) -> Option<String> {
    match symbology {
        "rm4scc" => {
            let s: String = raw.to_uppercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
            Some(if s.is_empty() { "SW1A1AA".into() } else { s })
        }
        "kix" => {
            let s: String = raw.to_uppercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
            Some(if s.is_empty() { "1234AB56".into() } else { s })
        }
        "australian-post" => {
            let mut d = clean_digits(raw);
            if d.len() < 2 || !matches!((d[0], d[1]), (1, 1) | (4, 5) | (5, 9) | (6, 2)) {
                let mut v = vec![1, 1];
                v.extend(d);
                d = v;
            }
            while d.len() < 10 {
                d.push(0);
            }
            d.truncate(10);
            Some(d.iter().map(|&b| (b'0' + b) as char).collect())
        }
        "usps-postnet" => {
            let mut d = clean_digits(raw);
            if d.is_empty() {
                return Some("902101234".into());
            }
            let target = if d.len() <= 5 { 5 } else if d.len() <= 9 { 9 } else { 11 };
            while d.len() < target {
                d.push(0);
            }
            d.truncate(target);
            Some(d.iter().map(|&b| (b'0' + b) as char).collect())
        }
        "usps-planet" => {
            let mut d = clean_digits(raw);
            if d.is_empty() {
                return Some("40123456789".into());
            }
            let target = if d.len() <= 11 { 11 } else { 13 };
            while d.len() < target {
                d.push(0);
            }
            d.truncate(target);
            Some(d.iter().map(|&b| (b'0' + b) as char).collect())
        }
        "usps-onecode" => {
            let mut d = clean_digits(raw);
            if d.is_empty() {
                return Some("01234567094987654321".into());
            }
            let target = if d.len() <= 20 {
                20
            } else if d.len() <= 25 {
                25
            } else if d.len() <= 29 {
                29
            } else {
                31
            };
            while d.len() < target {
                d.push(0);
            }
            d.truncate(target);
            if d[1] > 4 {
                d[1] = 1;
            }
            Some(d.iter().map(|&b| (b'0' + b) as char).collect())
        }
        "japan-post" => {
            let s: String = raw
                .to_uppercase()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            Some(if s.is_empty() { "1000001-1-1-1".into() } else { s })
        }
        _ => None,
    }
}
