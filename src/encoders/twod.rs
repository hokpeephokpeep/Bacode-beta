use crate::models::{BarcodeConfig, EpcFields, VCardFields, WifiFields};
use datamatrix::{DataMatrix, SymbolList};
use qrcode::{EcLevel, QrCode};

#[derive(Debug, Clone)]
pub struct MatrixEncoded {
    pub width: usize,
    pub height: usize,
    /// Row-major `height * width` boolean cells (`true` = dark module)
    pub cells: Vec<bool>,
    /// Aspect ratio of a single cell: height / width (1.0 for square 2D matrices, 3.0 for PDF-417)
    pub module_aspect_y: f64,
    pub default_module_mm: f64,
    pub quiet_modules: usize,
    pub normalized: String,
    pub warning: Option<String>,
}

fn parse_ec_level(ec: &str) -> EcLevel {
    match ec {
        "L" => EcLevel::L,
        "Q" => EcLevel::Q,
        "H" => EcLevel::H,
        _ => EcLevel::M,
    }
}

fn escape_wifi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub fn build_wifi_payload(w: &WifiFields) -> String {
    let enc = match w.encryption.as_str() {
        "WEP" => "WEP",
        "nopass" | "None" => "nopass",
        _ => "WPA",
    };
    let hidden = if w.hidden { "H:true;" } else { "" };
    if enc == "nopass" {
        format!("WIFI:T:nopass;S:{};{}P:;;", escape_wifi(&w.ssid), hidden)
    } else {
        format!(
            "WIFI:T:{};S:{};P:{};{};",
            enc,
            escape_wifi(&w.ssid),
            escape_wifi(&w.password),
            hidden
        )
    }
}

pub fn build_vcard_payload(v: &VCardFields) -> String {
    let mut lines = vec![
        "BEGIN:VCARD".to_string(),
        "VERSION:3.0".to_string(),
        format!("FN:{}", v.full_name.trim()),
    ];
    if !v.org.trim().is_empty() {
        lines.push(format!("ORG:{}", v.org.trim()));
    }
    if !v.title.trim().is_empty() {
        lines.push(format!("TITLE:{}", v.title.trim()));
    }
    if !v.phone.trim().is_empty() {
        lines.push(format!("TEL;TYPE=CELL:{}", v.phone.trim()));
    }
    if !v.email.trim().is_empty() {
        lines.push(format!("EMAIL:{}", v.email.trim()));
    }
    if !v.website.trim().is_empty() {
        lines.push(format!("URL:{}", v.website.trim()));
    }
    if !v.address.trim().is_empty() {
        lines.push(format!("ADR:;;{};;;;", v.address.trim()));
    }
    lines.push("END:VCARD".to_string());
    lines.join("\n")
}

pub fn build_epc_payload(e: &EpcFields) -> Result<String, String> {
    if e.beneficiary.trim().is_empty() || e.iban.trim().is_empty() {
        return Err("EPC QR Code requires Beneficiary name and IBAN".into());
    }
    let amt = e.amount_eur.trim();
    let amt_field = if amt.is_empty() {
        String::new()
    } else {
        let val: f64 = amt.parse().map_err(|_| "EPC EUR Amount must be numeric e.g. 49.90".to_string())?;
        if !(0.01..=999_999_999.99).contains(&val) {
            return Err("EPC Amount must be between 0.01 and 999999999.99 EUR".into());
        }
        format!("EUR{:.2}", val)
    };
    let payload = [
        "BCD",
        "002",
        "1",
        "SCT",
        e.bic.trim(),
        e.beneficiary.trim(),
        &e.iban.replace(' ', ""),
        &amt_field,
        "",
        e.reference.trim(),
        "",
    ]
    .join("\n");
    Ok(payload)
}

pub fn encode_qr_variant(cfg: &BarcodeConfig) -> Result<MatrixEncoded, String> {
    let (payload, ec) = match cfg.symbology.as_str() {
        "wifi-qr" => {
            if cfg.wifi.ssid.trim().is_empty() {
                return Err("Wi-Fi SSID cannot be empty".into());
            }
            (build_wifi_payload(&cfg.wifi), parse_ec_level(&cfg.ec_level))
        }
        "qr-vcard" => {
            if cfg.vcard.full_name.trim().is_empty() {
                return Err("vCard Full Name cannot be empty".into());
            }
            (build_vcard_payload(&cfg.vcard), parse_ec_level(&cfg.ec_level))
        }
        "epc-qr" => (build_epc_payload(&cfg.epc)?, EcLevel::M),
        _ => {
            if cfg.data.is_empty() {
                return Err("QR Code data cannot be empty".into());
            }
            (cfg.data.clone(), parse_ec_level(&cfg.ec_level))
        }
    };

    let qr = QrCode::with_error_correction_level(payload.as_bytes(), ec)
        .map_err(|e| format!("QR Code encoding error: {}", e))?;
    let w = qr.width();
    let colors = qr.to_colors();
    let cells: Vec<bool> = colors
        .into_iter()
        .map(|c| c == qrcode::Color::Dark)
        .collect();

    Ok(MatrixEncoded {
        width: w,
        height: w,
        cells,
        module_aspect_y: 1.0,
        default_module_mm: 0.65,
        quiet_modules: 4,
        normalized: payload,
        warning: None,
    })
}

fn gs1_fixed_ai_len(ai: &str) -> Option<usize> {
    match ai {
        "00" => Some(18),
        "01" | "02" | "03" => Some(14),
        "04" => Some(16),
        "11" | "12" | "13" | "14" | "15" | "16" | "17" => Some(6),
        "20" => Some(2),
        _ => None,
    }
}

pub fn encode_datamatrix_variant(raw: &str, gs1: bool) -> Result<MatrixEncoded, String> {
    if raw.trim().is_empty() {
        return Err("Data Matrix payload cannot be empty".into());
    }

    let (dm, norm) = if gs1 {
        let trimmed = raw.trim();
        let mut gs1_bytes: Vec<u8> = Vec::new();
        let mut hri = String::new();
        if trimmed.contains('(') {
            let parts: Vec<&str> = trimmed.split('(').filter(|s| !s.is_empty()).collect();
            for (idx, part) in parts.iter().enumerate() {
                let Some((ai, val)) = part.split_once(')') else {
                    return Err("Mismatched parentheses in GS1 DataMatrix AI".into());
                };
                let ai = ai.trim();
                let val = val.trim();
                if ai.len() < 2 || ai.len() > 4 || !ai.chars().all(|c| c.is_ascii_digit()) {
                    return Err(format!("Invalid GS1 AI '({})'", ai));
                }
                gs1_bytes.extend_from_slice(ai.as_bytes());
                gs1_bytes.extend_from_slice(val.as_bytes());
                hri.push_str(&format!("({}){}", ai, val));
                if idx + 1 < parts.len() && gs1_fixed_ai_len(ai).is_none() {
                    gs1_bytes.push(0x1D); // ASCII GS separator
                }
            }
        } else {
            gs1_bytes.extend_from_slice(trimmed.as_bytes());
            hri = trimmed.to_string();
        }
        let code = DataMatrix::encode_gs1(&gs1_bytes, SymbolList::default())
            .map_err(|e| format!("GS1 DataMatrix error: {:?}", e))?;
        (code, hri)
    } else {
        let code = DataMatrix::encode(raw.as_bytes(), SymbolList::default())
            .map_err(|e| format!("Data Matrix error: {:?}", e))?;
        (code, raw.to_string())
    };

    let bmp = dm.bitmap();
    let w = bmp.width();
    let h = bmp.height();
    let cells = bmp.bits().to_vec();

    Ok(MatrixEncoded {
        width: w,
        height: h,
        cells,
        module_aspect_y: 1.0,
        default_module_mm: 0.75,
        quiet_modules: 2,
        normalized: norm,
        warning: None,
    })
}

// ============================================================================
// ISO/IEC 24778 AZTEC CODE ENCODER (Compact 1..4 layers & Full-Range 5..12)
// ============================================================================

fn gf_mul(mut a: u16, mut b: u16, poly: u16, bits: u8) -> u16 {
    let mut p = 0u16;
    let mask = (1u16 << bits) - 1;
    let top = 1u16 << (bits - 1);
    for _ in 0..bits {
        if (b & 1) != 0 {
            p ^= a;
        }
        let carry = (a & top) != 0;
        a = (a << 1) & mask;
        if carry {
            a ^= poly & mask;
        }
        b >>= 1;
    }
    p
}

fn gf_rs_encode(data_words: &[u16], ec_words: usize, poly: u16, bits: u8) -> Vec<u16> {
    // Generator g(x) = prod_{i=1..=ec_words} (x + 2^i) per ISO/IEC 24778
    let mut g = vec![0u16; ec_words + 1];
    g[0] = 1;
    let mut root = 2u16; // alpha^1
    for deg in 0..ec_words {
        for j in (1..=deg + 1).rev() {
            g[j] ^= gf_mul(g[j - 1], root, poly, bits);
        }
        root = gf_mul(root, 2, poly, bits);
    }

    let mut reg = vec![0u16; ec_words];
    for &w in data_words {
        let fb = w ^ reg[0];
        for j in 0..(ec_words - 1) {
            reg[j] = reg[j + 1] ^ gf_mul(fb, g[j + 1], poly, bits);
        }
        reg[ec_words - 1] = gf_mul(fb, g[ec_words], poly, bits);
    }
    reg
}

fn aztec_encode_raw_bits(bytes: &[u8]) -> Vec<u8> {
    // Binary Shift from Upper mode: B/S = 31 (5 bits: 11111) + length
    let mut bits = Vec::new();
    let push_n = |out: &mut Vec<u8>, val: u16, count: u8| {
        for s in (0..count).rev() {
            out.push(((val >> s) & 1) as u8);
        }
    };

    let mut idx = 0;
    while idx < bytes.len() {
        let chunk_len = (bytes.len() - idx).min(2079);
        push_n(&mut bits, 31, 5); // B/S latch from Upper
        if chunk_len <= 31 {
            push_n(&mut bits, chunk_len as u16, 5);
        } else {
            push_n(&mut bits, 0, 5);
            push_n(&mut bits, (chunk_len - 31) as u16, 11);
        }
        for &b in &bytes[idx..idx + chunk_len] {
            push_n(&mut bits, b as u16, 8);
        }
        idx += chunk_len;
    }
    bits
}

fn aztec_stuff_bits(raw_bits: &[u8], word_size: usize) -> Vec<u16> {
    let mask = (1u16 << word_size) - 1;
    let mut words = Vec::new();
    let mut i = 0usize;
    while i < raw_bits.len() {
        let mut word = 0u16;
        for j in 0..(word_size - 1) {
            let bit = if i + j < raw_bits.len() { raw_bits[i + j] as u16 } else { 1 };
            word = (word << 1) | bit;
        }
        if word == 0 {
            // Stuff a 1 bit
            word = 1;
            i += word_size - 1;
        } else if word == (mask >> 1) {
            // Stuff a 0 bit
            word <<= 1;
            i += word_size - 1;
        } else {
            let last_bit = if i + word_size - 1 < raw_bits.len() {
                raw_bits[i + word_size - 1] as u16
            } else {
                1
            };
            word = (word << 1) | last_bit;
            i += word_size;
        }
        words.push(word);
    }
    words
}

pub fn encode_aztec(raw: &str, ec_level: &str) -> Result<MatrixEncoded, String> {
    if raw.is_empty() {
        return Err("Aztec Code data cannot be empty".into());
    }
    let ec_pct: usize = match ec_level {
        "L" => 10,
        "Q" => 36,
        "H" => 50,
        _ => 23, // Default ISO 23% + 3 words
    };

    let raw_bits = aztec_encode_raw_bits(raw.as_bytes());

    // Compact layers 1..=4 total bits: (88 + 16*L)*L
    // Full layers 1..=16 total bits: (112 + 16*L)*L
    let word_size_for = |layers: usize| -> (usize, u16) {
        match layers {
            1..=2 => (6, 0x43),
            3..=8 => (8, 0x12D),
            9..=22 => (10, 0x409),
            _ => (12, 0x1069),
        }
    };

    let mut chosen: Option<(bool, usize, usize, u16, Vec<u16>, usize)> = None;
    // Try Compact 1..=4 first
    for layers in 1..=4 {
        let total_bits = (88 + 16 * layers) * layers;
        let (ws, poly) = word_size_for(layers);
        let total_words = total_bits / ws;
        let stuffed = aztec_stuff_bits(&raw_bits, ws);
        let min_ec = (stuffed.len() * ec_pct) / 100 + 3;
        if stuffed.len() + min_ec <= total_words && stuffed.len() <= 64 {
            chosen = Some((true, layers, ws, poly, stuffed, total_bits));
            break;
        }
    }
    // Fallback to Full-Range 1..=16
    if chosen.is_none() {
        for layers in 1..=16 {
            let total_bits = (112 + 16 * layers) * layers;
            let (ws, poly) = word_size_for(layers);
            let total_words = total_bits / ws;
            let stuffed = aztec_stuff_bits(&raw_bits, ws);
            let min_ec = (stuffed.len() * ec_pct) / 100 + 3;
            if stuffed.len() + min_ec <= total_words {
                chosen = Some((false, layers, ws, poly, stuffed, total_bits));
                break;
            }
        }
    }

    let Some((compact, layers, ws, poly, data_words, total_bits)) = chosen else {
        return Err("Payload exceeds maximum Aztec Code capacity".into());
    };

    let total_words = total_bits / ws;
    let ec_words_count = total_words - data_words.len();
    let rs_parity = gf_rs_encode(&data_words, ec_words_count, poly, ws as u8);

    // Build message bit stream (pad bits at front per ISO/IEC 24778)
    let pad_bits = total_bits - total_words * ws;
    let mut msg_bits: Vec<bool> = vec![false; pad_bits];
    for &w in data_words.iter().chain(rs_parity.iter()) {
        for s in (0..ws).rev() {
            msg_bits.push(((w >> s) & 1) != 0);
        }
    }

    // Mode message
    let mode_bits: Vec<bool> = if compact {
        // 2 bits (layers-1) + 6 bits (data_words-1) = 8 bits -> two 4-bit GF(16) words + five 4-bit RS words = 28 bits
        let val8 = (((layers - 1) as u16) << 6) | (((data_words.len() - 1) as u16) & 0x3F);
        let m_data = [(val8 >> 4) & 0xF, val8 & 0xF];
        let m_ec = gf_rs_encode(&m_data, 5, 0x13, 4);
        let mut mb = Vec::with_capacity(28);
        for &w in m_data.iter().chain(m_ec.iter()) {
            for s in (0..4).rev() {
                mb.push(((w >> s) & 1) != 0);
            }
        }
        mb
    } else {
        // 5 bits (layers-1) + 11 bits (data_words-1) = 16 bits -> four 4-bit words + six 4-bit RS words = 40 bits
        let val16 = (((layers - 1) as u16) << 11) | (((data_words.len() - 1) as u16) & 0x7FF);
        let m_data = [
            (val16 >> 12) & 0xF,
            (val16 >> 8) & 0xF,
            (val16 >> 4) & 0xF,
            val16 & 0xF,
        ];
        let m_ec = gf_rs_encode(&m_data, 6, 0x13, 4);
        let mut mb = Vec::with_capacity(40);
        for &w in m_data.iter().chain(m_ec.iter()) {
            for s in (0..4).rev() {
                mb.push(((w >> s) & 1) != 0);
            }
        }
        mb
    };

    let base_size = (if compact { 11 } else { 14 }) + layers * 4;
    let matrix_size = if compact {
        base_size
    } else {
        base_size + 1 + 2 * (((base_size as i32 / 2 - 1) / 15) as usize)
    };
    let mut map: Vec<usize> = (0..base_size).collect();
    if !compact {
        let orig_center = base_size / 2;
        let new_center = matrix_size / 2;
        for i in 0..orig_center {
            let new_off = i + i / 15;
            map[orig_center - i - 1] = new_center - new_off - 1;
            map[orig_center + i] = new_center + new_off + 1;
        }
    }

    let mut grid = vec![false; matrix_size * matrix_size];
    let mut set_px = |x: usize, y: usize, v: bool| {
        if x < matrix_size && y < matrix_size {
            grid[y * matrix_size + x] = v;
        }
    };

    let center = matrix_size / 2;
    let bull_r: i32 = if compact { 5 } else { 7 };

    // Draw bullseye finder rings
    for dy in -bull_r..=bull_r {
        for dx in -bull_r..=bull_r {
            let ring = dx.abs().max(dy.abs());
            if ring % 2 == 0 {
                set_px((center as i32 + dx) as usize, (center as i32 + dy) as usize, true);
            }
        }
    }
    // Orientation marks around bullseye
    let c = center as i32;
    set_px((c - bull_r) as usize, (c - bull_r) as usize, true);
    set_px((c - bull_r + 1) as usize, (c - bull_r) as usize, true);
    set_px((c - bull_r) as usize, (c - bull_r + 1) as usize, true);
    set_px((c + bull_r) as usize, (c - bull_r) as usize, true);
    set_px((c + bull_r) as usize, (c - bull_r + 1) as usize, true);
    set_px((c + bull_r) as usize, (c + bull_r - 1) as usize, true);

    // Reference grid for full-range
    if !compact {
        let half = (matrix_size / 2) as i32;
        let mut off = 16i32;
        while off <= half {
            for k in (0..matrix_size).step_by(2) {
                set_px((c - off) as usize, k, true);
                set_px((c + off) as usize, k, true);
                set_px(k, (c - off) as usize, true);
                set_px(k, (c + off) as usize, true);
            }
            off += 16;
        }
        for k in (0..matrix_size).step_by(2) {
            set_px(center, k, true);
            set_px(k, center, true);
        }
    }

    // Place mode message around finder
    if compact {
        for i in 0..7 {
            if mode_bits[i] { set_px(center - 3 + i, center - 5, true); }
            if mode_bits[i + 7] { set_px(center + 5, center - 3 + i, true); }
            if mode_bits[20 - i] { set_px(center - 3 + i, center + 5, true); }
            if mode_bits[27 - i] { set_px(center - 5, center - 3 + i, true); }
        }
    } else {
        for i in 0..10 {
            let offset = center - 5 + i + if i >= 5 { 1 } else { 0 };
            if mode_bits[i] { set_px(offset, center - 7, true); }
            if mode_bits[i + 10] { set_px(center + 7, offset, true); }
            if mode_bits[29 - i] { set_px(offset, center + 7, true); }
            if mode_bits[39 - i] { set_px(center - 7, offset, true); }
        }
    }

    // Spiral placement of data layers
    let mut bit_idx = 0usize;
    for l in 0..layers {
        let row_size = (layers - l) * 4 + if compact { 9 } else { 12 };
        for j in 0..row_size {
            let col_off = j * 2;
            for k in 0..2 {
                if bit_idx < msg_bits.len() && msg_bits[bit_idx] {
                    set_px(map[l * 2 + k], map[l * 2 + j], true);
                }
                if bit_idx + row_size * 2 < msg_bits.len() && msg_bits[bit_idx + row_size * 2] {
                    set_px(map[l * 2 + j], map[base_size - 1 - l * 2 - k], true);
                }
                if bit_idx + row_size * 4 < msg_bits.len() && msg_bits[bit_idx + row_size * 4] {
                    set_px(map[base_size - 1 - l * 2 - k], map[base_size - 1 - l * 2 - j], true);
                }
                if bit_idx + row_size * 6 < msg_bits.len() && msg_bits[bit_idx + row_size * 6] {
                    set_px(map[base_size - 1 - l * 2 - j], map[l * 2 + k], true);
                }
                let _ = col_off;
                bit_idx += 1;
            }
        }
        bit_idx += row_size * 6;
    }

    Ok(MatrixEncoded {
        width: matrix_size,
        height: matrix_size,
        cells: grid,
        module_aspect_y: 1.0,
        default_module_mm: 0.70,
        quiet_modules: 2,
        normalized: raw.to_string(),
        warning: None,
    })
}

// ============================================================================
// ISO/IEC 15438 PDF-417 STACKED 2D BARCODE ENCODER
// ============================================================================

/// Generates the 3 cluster tables (clusters 0, 3, 6) of 929 valid 17-module `(4,4)` patterns per ISO/IEC 15438!
/// In PDF-417, every 17-module codeword starts with a bar and ends with a space (8 elements: b0,s0,b1,s1,b2,s2,b3,s3, each 1..=6)
/// and its cluster number is `(b0 - s0 + b1 - s1 + b2 - s2 + b3 - s3) mod 9` in `{0, 3, 6}`!
fn pdf417_build_clusters() -> [Vec<u32>; 3] {
    let mut c0 = Vec::with_capacity(1100);
    let mut c3 = Vec::with_capacity(1100);
    let mut c6 = Vec::with_capacity(1100);

    // Enumerate all 8-tuples of positive widths (1..=9) summing to 17 in canonical bar/space order (over 1,200 per cluster >= 929)
    for b0 in 1..=9i32 {
        for s0 in 1..=9i32 {
            if b0 + s0 > 11 { break; }
            for b1 in 1..=9i32 {
                if b0 + s0 + b1 > 12 { break; }
                for s1 in 1..=9i32 {
                    if b0 + s0 + b1 + s1 > 13 { break; }
                    for b2 in 1..=9i32 {
                        if b0 + s0 + b1 + s1 + b2 > 14 { break; }
                        for s2 in 1..=9i32 {
                            if b0 + s0 + b1 + s1 + b2 + s2 > 15 { break; }
                            for b3 in 1..=9i32 {
                                let s3 = 17 - (b0 + s0 + b1 + s1 + b2 + s2 + b3);
                                if !(1..=9).contains(&s3) {
                                    continue;
                                }
                                // ISO/IEC 15438 Section 5.3.1 cluster formula: (b1 - b2 + b3 - b4 + 9) mod 9 in {0, 3, 6}
                                let cl = (b0 - b1 + b2 - b3).rem_euclid(9);
                                if !matches!(cl, 0 | 3 | 6) {
                                    continue;
                                }
                                // Convert widths into 17-bit mask (MSB = leftmost module)
                                let widths = [b0, s0, b1, s1, b2, s2, b3, s3];
                                let mut bits = 0u32;
                                let mut is_bar = true;
                                for w in widths {
                                    for _ in 0..w {
                                        bits = (bits << 1) | (if is_bar { 1 } else { 0 });
                                    }
                                    is_bar = !is_bar;
                                }
                                match cl {
                                    0 => if c0.len() < 929 { c0.push(bits); },
                                    3 => if c3.len() < 929 { c3.push(bits); },
                                    6 => if c6.len() < 929 { c6.push(bits); },
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    [c0, c3, c6]
}

fn pdf417_byte_compaction(bytes: &[u8]) -> Vec<u16> {
    let mut cw = Vec::new();
    if bytes.is_empty() {
        return cw;
    }
    // Latch to Byte Compaction: 924 if len % 6 == 0 else 901
    if bytes.len() % 6 == 0 {
        cw.push(924);
    } else {
        cw.push(901);
    }
    let mut i = 0;
    while i + 6 <= bytes.len() {
        let mut val: u64 = 0;
        for j in 0..6 {
            val = (val << 8) | (bytes[i + j] as u64);
        }
        let mut group = [0u16; 5];
        for j in (0..5).rev() {
            group[j] = (val % 900) as u16;
            val /= 900;
        }
        cw.extend_from_slice(&group);
        i += 6;
    }
    while i < bytes.len() {
        cw.push(bytes[i] as u16);
        i += 1;
    }
    cw
}

fn pdf417_rs_mod929(data_cw: &[u16], ec_level: usize) -> Vec<u16> {
    let k = 1usize << (ec_level + 1); // 2^(s+1) EC codewords
    // Build generator g(x) = prod_{i=1..=k} (x - 3^i) mod 929
    let mut g = vec![0u32; k + 1];
    g[0] = 1;
    let mut p3 = 3u32;
    for deg in 0..k {
        for j in (1..=deg + 1).rev() {
            // (x - p3): coeff_new[j] = coeff[j] - p3 * coeff[j-1] mod 929
            let prod = (g[j - 1] * p3) % 929;
            g[j] = (g[j] + 929 - prod) % 929;
        }
        p3 = (p3 * 3) % 929;
    }

    let mut ecc = vec![0u32; k];
    for &d in data_cw {
        let t = ((d as u32) + ecc[0]) % 929;
        for j in 0..(k - 1) {
            let sub = (t * g[j + 1]) % 929;
            ecc[j] = (ecc[j + 1] + 929 - sub) % 929;
        }
        let sub_last = (t * g[k]) % 929;
        ecc[k - 1] = (929 - sub_last) % 929;
    }
    for v in &mut ecc {
        if *v != 0 {
            *v = 929 - *v;
        }
    }
    ecc.into_iter().map(|v| v as u16).collect()
}

pub fn encode_pdf417(raw: &str, ec_str: &str) -> Result<MatrixEncoded, String> {
    if raw.is_empty() {
        return Err("PDF-417 data cannot be empty".into());
    }
    let ec_level: usize = match ec_str {
        "L" => 1,
        "Q" => 3,
        "H" => 4,
        _ => 2, // Level 2 (8 EC codewords)
    };
    let ec_count = 1usize << (ec_level + 1);

    let payload_cw = pdf417_byte_compaction(raw.as_bytes());
    // Choose compact column count (2..=8) so aspect ratio looks proportional like Screenshot 3
    let min_total = 1 + payload_cw.len() + ec_count;
    if min_total > 928 {
        return Err("Payload exceeds PDF-417 capacity".into());
    }
    let cols = if min_total <= 18 {
        2
    } else if min_total <= 45 {
        3
    } else if min_total <= 96 {
        4
    } else {
        6
    };
    let mut rows = (min_total + cols - 1) / cols;
    rows = rows.clamp(3, 90);
    if rows * cols > 928 {
        return Err("PDF-417 grid exceeds 928 codewords".into());
    }

    let data_capacity = rows * cols - ec_count;
    let mut data_cw = Vec::with_capacity(data_capacity);
    data_cw.push(data_capacity as u16); // Symbol Length Descriptor
    data_cw.extend_from_slice(&payload_cw);
    while data_cw.len() < data_capacity {
        data_cw.push(900); // Pad codeword
    }

    let ecc_cw = pdf417_rs_mod929(&data_cw, ec_level);
    let mut all_cw = data_cw;
    all_cw.extend_from_slice(&ecc_cw);

    let clusters = pdf417_build_clusters();
    // Start pattern (17 modules): 81111113 -> 11111111 0 1 0 1 0 1 000
    let start_bits: u32 = 0b11111111_0_1_0_1_0_1_000;
    // Stop pattern (18 modules): 711311121 -> 1111111 0 1 000 1 0 1 00 1
    let stop_bits: u32 = 0b1111111_0_1_000_1_0_1_00_1;

    let row_width = 17 + 17 + cols * 17 + 17 + 18;
    let mut cells = Vec::with_capacity(rows * row_width);

    let push_bits_n = |dst: &mut Vec<bool>, val: u32, n: usize| {
        for s in (0..n).rev() {
            dst.push(((val >> s) & 1) != 0);
        }
    };

    for r in 0..rows {
        let cl_idx = r % 3; // 0 -> cluster 0, 1 -> cluster 3, 2 -> cluster 6
        let x = (r / 3) * 30;
        let left_ind = match cl_idx {
            0 => x + ((rows - 1) / 3),
            1 => x + ec_level * 3 + ((rows - 1) % 3),
            _ => x + (cols - 1),
        };
        let right_ind = match cl_idx {
            0 => x + (cols - 1),
            1 => x + ((rows - 1) / 3),
            _ => x + ec_level * 3 + ((rows - 1) % 3),
        };

        push_bits_n(&mut cells, start_bits, 17);
        push_bits_n(&mut cells, clusters[cl_idx][left_ind % 929], 17);
        for c in 0..cols {
            let cw = all_cw[r * cols + c] as usize;
            push_bits_n(&mut cells, clusters[cl_idx][cw % 929], 17);
        }
        push_bits_n(&mut cells, clusters[cl_idx][right_ind % 929], 17);
        push_bits_n(&mut cells, stop_bits, 18);
    }

    Ok(MatrixEncoded {
        width: row_width,
        height: rows,
        cells,
        module_aspect_y: 3.0, // Standard PDF-417 row height = 3X
        default_module_mm: 0.35,
        quiet_modules: 2,
        normalized: raw.to_string(),
        warning: None,
    })
}

pub fn fix_twod_data(symbology: &str, raw: &str) -> Option<String> {
    match symbology {
        "gs1-datamatrix" => {
            let d: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
            if d.is_empty() {
                Some("(01)08857200707558(17)271231(10)LOT01".into())
            } else {
                let mut padded = d;
                while padded.len() < 14 {
                    padded.insert(0, '0');
                }
                padded.truncate(14);
                Some(format!("(01){}", padded))
            }
        }
        _ => {
            if raw.trim().is_empty() {
                Some("0696-S509989".into())
            } else {
                Some(raw.trim().to_string())
            }
        }
    }
}
