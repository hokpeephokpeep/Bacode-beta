use crate::encoders::retail::{clean_digits, gs1_mod10_check_digit};

#[derive(Debug, Clone)]
pub struct LinearEncoded {
    pub modules: Vec<u8>,
    pub quiet_zone_modules: usize,
    pub display_text: String,
    pub normalized: String,
    pub has_bearer_frame: bool,
    pub warning: Option<String>,
}

// ISO/IEC 15417 Code-128 width patterns (0..=106). 0..=105 are 6 elements (11 modules), 106 (Stop) is 7 elements (13 modules).
const CODE128_PATTERNS: [&str; 107] = [
    "212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212", "221213",
    "221312", "231212", "112232", "122132", "122231", "113222", "123122", "123221", "223211", "221132",
    "221231", "213212", "223112", "312131", "311222", "321122", "321221", "312212", "322112", "322211",
    "212123", "212321", "232121", "111323", "131123", "131321", "112313", "132113", "132311", "211313",
    "231113", "231311", "112133", "112331", "132131", "113123", "113321", "133121", "313121", "211331",
    "231131", "213113", "213311", "213131", "311123", "311321", "331121", "312113", "312311", "332111",
    "314111", "221411", "431111", "111224", "111422", "121124", "121421", "141122", "141221", "112214",
    "112412", "122114", "122411", "142112", "142211", "241211", "221114", "413111", "241112", "134111",
    "111242", "121142", "121241", "114212", "124112", "124211", "411212", "421112", "421211", "212141",
    "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311", "113141",
    "114131", "311141", "411131", "211412", "211214", "211232", "2331112",
];

fn append_widths(modules: &mut Vec<u8>, widths: &str, start_bar: bool) {
    let mut is_bar = start_bar;
    for ch in widths.chars() {
        let count = (ch as u8).saturating_sub(b'0') as usize;
        for _ in 0..count {
            modules.push(if is_bar { 1 } else { 0 });
        }
        is_bar = !is_bar;
    }
}

fn count_leading_digits(bytes: &[u8]) -> usize {
    bytes.iter().take_while(|&&b| b.is_ascii_digit()).count()
}

/// Encode bytes/tokens into Code-128 symbol values (0..=105), supporting FNC1 token (`0xFF`).
fn encode_code128_values(tokens: &[u8], code_set: &str) -> Result<Vec<usize>, String> {
    if tokens.is_empty() {
        return Err("Data cannot be empty".into());
    }
    for &b in tokens {
        if b != 0xFF && b > 127 {
            return Err("Code-128 accepts standard ASCII characters (0..127)".into());
        }
    }

    let mut vals: Vec<usize> = Vec::new();
    match code_set {
        "A" => {
            vals.push(103); // Start A
            for &b in tokens {
                if b == 0xFF {
                    vals.push(102);
                } else if b < 32 {
                    vals.push((b + 64) as usize);
                } else if b <= 95 {
                    vals.push((b - 32) as usize);
                } else {
                    return Err(format!("Character '{}' is not valid in Code-128 Set A (use Auto or Set B)", b as char));
                }
            }
        }
        "B" => {
            vals.push(104); // Start B
            for &b in tokens {
                if b == 0xFF {
                    vals.push(102);
                } else if (32..=127).contains(&b) {
                    vals.push((b - 32) as usize);
                } else {
                    return Err("Control characters are not valid in Code-128 Set B (use Auto or Set A)".into());
                }
            }
        }
        "C" => {
            let digits_only: Vec<u8> = tokens.iter().copied().filter(|&b| b != 0xFF).collect();
            if digits_only.iter().any(|b| !b.is_ascii_digit()) || digits_only.len() % 2 != 0 {
                return Err("Code-128 Set C requires an even number of numeric digits".into());
            }
            vals.push(105); // Start C
            let mut i = 0;
            while i < tokens.len() {
                if tokens[i] == 0xFF {
                    vals.push(102);
                    i += 1;
                } else if i + 1 < tokens.len() && tokens[i].is_ascii_digit() && tokens[i + 1].is_ascii_digit() {
                    let pair = (tokens[i] - b'0') * 10 + (tokens[i + 1] - b'0');
                    vals.push(pair as usize);
                    i += 2;
                } else {
                    return Err("Code-128 Set C requires even digit pairs between FNC1 markers".into());
                }
            }
        }
        _ => {
            // Auto optimal switching
            let mut i = 0;
            // Decide start set (skip leading FNC1 when peeking digits)
            let peek_start = if tokens[0] == 0xFF { &tokens[1..] } else { tokens };
            let lead_d = count_leading_digits(peek_start);
            let mut cur_set = if (lead_d >= 4) || (lead_d == 2 && peek_start.len() == 2) {
                vals.push(105); // Start C
                'C'
            } else if peek_start.first().map(|&b| b < 32).unwrap_or(false) {
                vals.push(103); // Start A
                'A'
            } else {
                vals.push(104); // Start B
                'B'
            };

            while i < tokens.len() {
                let b = tokens[i];
                if b == 0xFF {
                    vals.push(102); // FNC1 valid in A, B, and C
                    i += 1;
                    continue;
                }

                let rem_digits = count_leading_digits(&tokens[i..]);
                if cur_set == 'C' {
                    if rem_digits >= 2 {
                        let pair = (tokens[i] - b'0') * 10 + (tokens[i + 1] - b'0');
                        vals.push(pair as usize);
                        i += 2;
                        continue;
                    } else {
                        // Switch out of C to A or B
                        if b < 32 {
                            vals.push(101); // Code A
                            cur_set = 'A';
                        } else {
                            vals.push(100); // Code B
                            cur_set = 'B';
                        }
                    }
                } else {
                    // Check if worthwhile switching to C (4+ digits, or 2 digits at end, or 4+ even digits)
                    if (rem_digits >= 4 && rem_digits % 2 == 0) || (rem_digits >= 6) {
                        if rem_digits % 2 == 1 {
                            // Encode 1 digit in current set first so an even run enters Set C
                            vals.push((b - 32) as usize);
                            i += 1;
                        }
                        vals.push(99); // Code C
                        cur_set = 'C';
                        continue;
                    }
                }

                if cur_set == 'B' {
                    if (32..=127).contains(&b) {
                        vals.push((b - 32) as usize);
                        i += 1;
                    } else {
                        vals.push(101); // Code A
                        cur_set = 'A';
                    }
                } else if cur_set == 'A' {
                    if b < 32 {
                        vals.push((b + 64) as usize);
                        i += 1;
                    } else if b <= 95 {
                        vals.push((b - 32) as usize);
                        i += 1;
                    } else {
                        vals.push(100); // Code B
                        cur_set = 'B';
                    }
                }
            }
        }
    }

    // Modulo-103 checksum
    let mut sum: usize = vals[0];
    for (pos, &v) in vals.iter().enumerate().skip(1) {
        sum += pos * v;
    }
    vals.push(sum % 103);
    vals.push(106); // Stop
    Ok(vals)
}

pub fn encode_code128(raw: &str, code_set: &str, light_margin: bool) -> Result<LinearEncoded, String> {
    let vals = encode_code128_values(raw.as_bytes(), code_set)?;
    let mut modules = Vec::with_capacity(vals.len() * 11 + 4);
    for v in vals {
        append_widths(&mut modules, CODE128_PATTERNS[v], true);
    }
    let disp = if light_margin {
        format!("< {} >", raw)
    } else {
        raw.to_string()
    };
    Ok(LinearEncoded {
        modules,
        quiet_zone_modules: 10,
        display_text: disp,
        normalized: raw.to_string(),
        has_bearer_frame: false,
        warning: None,
    })
}

pub fn encode_gs1_128(raw: &str) -> Result<LinearEncoded, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("GS1-128 requires at least one Application Identifier e.g. (01)98898765432106".into());
    }

    let mut tokens: Vec<u8> = vec![0xFF]; // Leading FNC1 marks GS1-128
    let mut hri = String::new();
    let mut warning = None;

    if trimmed.contains('(') {
        let parts: Vec<&str> = trimmed.split('(').filter(|s| !s.is_empty()).collect();
        for (idx, part) in parts.iter().enumerate() {
            let Some((ai, val)) = part.split_once(')') else {
                return Err("Mismatched parentheses in GS1 Application Identifier".into());
            };
            let ai = ai.trim();
            let val = val.trim();
            if let Some(w) = super::validate_gs1_ai(ai, val)? {
                warning = Some(w);
            }
            tokens.extend_from_slice(ai.as_bytes());
            tokens.extend_from_slice(val.as_bytes());
            hri.push_str(&format!("({}){}", ai, val));

            let is_last = idx + 1 == parts.len();
            if !is_last && super::gs1_fixed_ai_len(ai).is_none() {
                tokens.push(0xFF); // Group Separator FNC1 after variable-length AI
            }
        }
    } else {
        // Raw digits: assume AI (01) if 14 digits
        tokens.extend_from_slice(trimmed.as_bytes());
        if trimmed.len() == 16 && trimmed.starts_with("01") {
            hri = format!("(01){}", &trimmed[2..]);
        } else {
            hri = trimmed.to_string();
        }
    }

    let vals = encode_code128_values(&tokens, "Auto")?;
    let mut modules = Vec::with_capacity(vals.len() * 11 + 4);
    for v in vals {
        append_widths(&mut modules, CODE128_PATTERNS[v], true);
    }

    Ok(LinearEncoded {
        modules,
        quiet_zone_modules: 10,
        display_text: hri.clone(),
        normalized: hri,
        has_bearer_frame: false,
        warning,
    })
}

// ISO/IEC 16388 Code-39
const CODE39_CHARS: &[u8; 43] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%";
const CODE39_PATTERNS: [&str; 44] = [
    "111331311", "311311113", "113311113", "313311111", "111331113", // 0-4
    "311331111", "113331111", "111311313", "311311311", "113311311", // 5-9
    "311113113", "113113113", "313113111", "111133113", "311133111", // A-E
    "113133111", "111113313", "311113311", "113113311", "111133311", // F-J
    "311111133", "113111133", "313111131", "111131133", "311131131", // K-O
    "113131131", "111111333", "311111331", "113111331", "111131331", // P-T
    "331111113", "133111113", "333111111", "131131113", "331131111", // U-Y
    "133131111", "131111313", "331111311", "133111311", "131313111", // Z, -, ., space, $
    "131311131", "131113131", "111313131", "131131311",              // /, +, %, *
];

pub fn encode_code39(raw: &str, include_checksum: bool) -> Result<LinearEncoded, String> {
    let trimmed = raw.trim().trim_matches('*').to_uppercase();
    if trimmed.is_empty() {
        return Err("Code-39 data cannot be empty".into());
    }
    let mut indices = Vec::with_capacity(trimmed.len() + 1);
    for b in trimmed.bytes() {
        let Some(pos) = CODE39_CHARS.iter().position(|&c| c == b) else {
            return Err(format!(
                "Invalid Code-39 character '{}'. Allowed: 0-9, A-Z, space, - . $ / + %",
                b as char
            ));
        };
        indices.push(pos);
    }
    if include_checksum {
        let sum: usize = indices.iter().sum();
        indices.push(sum % 43);
    }

    let mut modules = Vec::new();
    append_widths(&mut modules, CODE39_PATTERNS[43], true); // Start *
    for idx in &indices {
        modules.push(0); // Inter-character gap
        append_widths(&mut modules, CODE39_PATTERNS[*idx], true);
    }
    modules.push(0);
    append_widths(&mut modules, CODE39_PATTERNS[43], true); // Stop *

    Ok(LinearEncoded {
        modules,
        quiet_zone_modules: 10,
        display_text: format!("*{}*", trimmed),
        normalized: trimmed,
        has_bearer_frame: false,
        warning: None,
    })
}

// Code-93 (USS-93) 48 patterns (each 9 modules, 6 elements)
const CODE93_CHARS: &[u8; 43] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%";
const CODE93_PATTERNS: [&str; 48] = [
    "131112", "111213", "111312", "111411", "121113", "121212", "121311", "111114", "131211", "141111", // 0-9
    "211113", "211212", "211311", "221112", "221211", "231111", "112113", "112212", "112311", "122112", // A-J
    "132111", "111123", "111222", "111321", "121122", "131121", "212112", "212211", "211122", "211221", // K-T
    "221121", "222111", "112122", "112221", "122121", "123111", "121131", "311112", "311211", "321111", // U-Z, -, ., sp, $
    "112131", "113121", "211131", "121221", "312111", "311121", "122211", "111141",                      // /, +, %, ($), (%), (/), (+), Start/Stop
];

fn code93_encode_ascii_byte(b: u8, out: &mut Vec<usize>) -> Result<(), String> {
    if b > 127 {
        return Err("Code-93 accepts ASCII characters 0..127".into());
    }
    if let Some(pos) = CODE93_CHARS.iter().position(|&c| c == b) {
        out.push(pos);
        return Ok(());
    }
    // Extended Code-93 shift sequences: 43=($), 44=(%), 45=(/), 46=(+)
    match b {
        0 => { out.push(44); out.push(30); } // (%)U
        1..=26 => { out.push(43); out.push((b - 1 + 10) as usize); } // ($)A..Z
        27..=31 => { out.push(44); out.push((b - 27 + 10) as usize); } // (%)A..E
        33..=44 | 47 | 58 => {
            // (/)+A..Z mapping for punctuation not in base set
            if b == 58 {
                out.push(45); out.push(35); // (/)Z for ':'
            } else {
                out.push(45); out.push((b - 33 + 10) as usize);
            }
        }
        59..=63 => { out.push(44); out.push((b - 59 + 15) as usize); } // (%)F..J
        64 => { out.push(44); out.push(31); } // (%)V
        91..=95 => { out.push(44); out.push((b - 91 + 20) as usize); } // (%)K..O
        96 => { out.push(44); out.push(32); } // (%)W
        97..=122 => { out.push(46); out.push((b - 97 + 10) as usize); } // (+)A..Z
        123..=127 => { out.push(44); out.push((b - 123 + 25) as usize); } // (%)P..T
        _ => return Err("Unsupported byte in Code-93".into()),
    }
    Ok(())
}

fn code93_mod47(vals: &[usize], max_weight: usize) -> usize {
    let mut sum = 0usize;
    let mut w = 1usize;
    for &v in vals.iter().rev() {
        sum += v * w;
        w += 1;
        if w > max_weight {
            w = 1;
        }
    }
    sum % 47
}

pub fn encode_code93(raw: &str) -> Result<LinearEncoded, String> {
    if raw.is_empty() {
        return Err("Code-93 data cannot be empty".into());
    }
    let mut vals = Vec::new();
    for b in raw.bytes() {
        code93_encode_ascii_byte(b, &mut vals)?;
    }
    let c_chk = code93_mod47(&vals, 20);
    vals.push(c_chk);
    let k_chk = code93_mod47(&vals, 15);
    vals.push(k_chk);

    let mut modules = Vec::with_capacity((vals.len() + 2) * 9 + 2);
    append_widths(&mut modules, CODE93_PATTERNS[47], true); // Start
    for v in vals {
        append_widths(&mut modules, CODE93_PATTERNS[v], true);
    }
    append_widths(&mut modules, CODE93_PATTERNS[47], true); // Stop
    modules.push(1); // Termination bar

    Ok(LinearEncoded {
        modules,
        quiet_zone_modules: 10,
        display_text: raw.to_string(),
        normalized: raw.to_string(),
        has_bearer_frame: false,
        warning: None,
    })
}

// Codabar
const CODABAR_CHARS: &[u8; 20] = b"0123456789-$:/.+ABCD";
const CODABAR_PATTERNS: [&str; 20] = [
    "1111133", "1111331", "1113113", "3311111", "1131131",
    "3111131", "1311113", "1311311", "1331111", "3113111",
    "1113311", "1133111", "3111313", "3131113", "3131311",
    "1131313", "1133131", "1313113", "1113133", "1113331",
];

pub fn encode_codabar(raw: &str) -> Result<LinearEncoded, String> {
    let mut s = raw.trim().to_uppercase();
    if s.is_empty() {
        return Err("Codabar data cannot be empty".into());
    }
    let first = s.as_bytes()[0];
    let last = *s.as_bytes().last().unwrap();
    if !matches!(first, b'A' | b'B' | b'C' | b'D') {
        s.insert(0, 'A');
    }
    if s.len() == 1 || !matches!(last, b'A' | b'B' | b'C' | b'D') {
        s.push('B');
    }

    let bytes = s.as_bytes();
    let mut modules = Vec::new();
    for (idx, &b) in bytes.iter().enumerate() {
        if idx > 0 && idx + 1 < bytes.len() && matches!(b, b'A' | b'B' | b'C' | b'D') {
            return Err("Start/stop letters A, B, C, D are only allowed at the beginning and end of Codabar".into());
        }
        let Some(pos) = CODABAR_CHARS.iter().position(|&c| c == b) else {
            return Err(format!("Invalid Codabar character '{}'. Allowed: 0-9, - $ : / . + and A..D guards", b as char));
        };
        if idx > 0 {
            modules.push(0); // Inter-character space
        }
        append_widths(&mut modules, CODABAR_PATTERNS[pos], true);
    }

    // Display without start/stop letters just like Appsforlife Screenshot 1 ("1234567890")
    let hri = s[1..s.len() - 1].to_string();
    Ok(LinearEncoded {
        modules,
        quiet_zone_modules: 10,
        display_text: hri,
        normalized: s,
        has_bearer_frame: false,
        warning: None,
    })
}

// Interleaved 2 of 5 & ITF-14
const ITF_WEIGHTS: [[u8; 5]; 10] = [
    [1, 1, 3, 3, 1], // 0
    [3, 1, 1, 1, 3], // 1
    [1, 3, 1, 1, 3], // 2
    [3, 3, 1, 1, 1], // 3
    [1, 1, 3, 1, 3], // 4
    [3, 1, 3, 1, 1], // 5
    [1, 3, 3, 1, 1], // 6
    [1, 1, 1, 3, 3], // 7
    [3, 1, 1, 3, 1], // 8
    [1, 3, 1, 3, 1], // 9
];

pub fn encode_itf(raw: &str, include_checksum: bool) -> Result<LinearEncoded, String> {
    if raw.chars().any(|c| !c.is_ascii_digit() && c != ' ' && c != '-') {
        return Err("Interleaved 2 of 5 accepts numeric digits only".into());
    }
    let mut d = clean_digits(raw);
    if d.is_empty() {
        return Err("Interleaved 2 of 5 requires numeric digits".into());
    }
    if include_checksum && d.len() % 2 == 1 {
        let cd = gs1_mod10_check_digit(&d);
        d.push(cd);
    }
    if d.len() % 2 != 0 {
        return Err(format!(
            "Interleaved 2 of 5 requires an even number of digits (got {}) — click Fix errors to pad a leading 0",
            d.len()
        ));
    }

    let mut modules = vec![1, 0, 1, 0]; // Start: NNNN
    for chunk in d.chunks(2) {
        let b_w = ITF_WEIGHTS[chunk[0] as usize];
        let s_w = ITF_WEIGHTS[chunk[1] as usize];
        for k in 0..5 {
            for _ in 0..b_w[k] {
                modules.push(1);
            }
            for _ in 0..s_w[k] {
                modules.push(0);
            }
        }
    }
    // Stop: Wide bar (3), narrow space (1), narrow bar (1)
    modules.extend_from_slice(&[1, 1, 1, 0, 1]);

    let norm: String = d.iter().map(|&x| (b'0' + x) as char).collect();
    Ok(LinearEncoded {
        modules,
        quiet_zone_modules: 10,
        display_text: norm.clone(),
        normalized: norm,
        has_bearer_frame: false,
        warning: None,
    })
}

pub fn encode_itf14(raw: &str, bearer_bars: bool) -> Result<LinearEncoded, String> {
    if raw.chars().any(|c| !c.is_ascii_digit() && c != ' ' && c != '-') {
        return Err("ITF-14 accepts numeric digits only (13 or 14 digits)".into());
    }
    let mut d = clean_digits(raw);
    let mut calc_warn = None;
    if d.len() == 13 {
        let cd = gs1_mod10_check_digit(&d);
        d.push(cd);
        let s: String = d.iter().map(|&x| (b'0' + x) as char).collect();
        calc_warn = Some(format!("Calculated ITF-14 check digit '{}' -> encoded {}", cd, s));
    } else if d.len() == 14 {
        let exp = gs1_mod10_check_digit(&d[..13]);
        if d[13] != exp {
            return Err(format!("Invalid ITF-14 check digit: got {}, expected {}", d[13], exp));
        }
    } else {
        return Err(format!("ITF-14 requires 13 or 14 digits (got {})", d.len()));
    }
    let s: String = d.iter().map(|&x| (b'0' + x) as char).collect();
    let mut enc = encode_itf(&s, false)?;
    enc.has_bearer_frame = bearer_bars;
    enc.warning = calc_warn;
    Ok(enc)
}

// Pharmacode (Laetus One-Track: integer 3..=131070)
pub fn encode_pharmacode(raw: &str) -> Result<LinearEncoded, String> {
    let trimmed = raw.trim();
    let val: u32 = trimmed
        .parse()
        .map_err(|_| "Pharmacode requires an integer between 3 and 131070".to_string())?;
    if !(3..=131070).contains(&val) {
        return Err("Pharmacode value must be between 3 and 131070".into());
    }

    let mut bars_rtl = Vec::new(); // true = wide (3), false = narrow (1)
    let mut n = val;
    while n > 0 {
        if n % 2 == 0 {
            bars_rtl.push(true);
            n = (n - 2) / 2;
        } else {
            bars_rtl.push(false);
            n = (n - 1) / 2;
        }
    }
    bars_rtl.reverse();

    let mut modules = Vec::new();
    for (idx, &wide) in bars_rtl.iter().enumerate() {
        if idx > 0 {
            modules.extend_from_slice(&[0, 0]); // 2-module space (1.0mm when X=0.5mm)
        }
        if wide {
            modules.extend_from_slice(&[1, 1, 1]); // Wide bar (1.5mm)
        } else {
            modules.push(1); // Narrow bar (0.5mm)
        }
    }

    Ok(LinearEncoded {
        modules,
        quiet_zone_modules: 12,
        display_text: val.to_string(),
        normalized: val.to_string(),
        has_bearer_frame: false,
        warning: None,
    })
}

// SEMI T1-95 / IBM BC412 (35 characters: 0-9, A-Z excluding 'O')
// Single-width bars (width 1) separated by spaces of width 1..4 totaling 12 modules per character.
const BC412_CHARS: &[u8; 35] = b"0R9GLV4MPX2J7F6I1CQZ3ETN85YABDHSKWU";
const BC412_SPACES: [[u8; 4]; 35] = [
    [1, 1, 1, 5], [1, 2, 1, 4], [1, 3, 1, 3], [1, 4, 1, 2], [1, 5, 1, 1],
    [1, 1, 2, 4], [1, 2, 2, 3], [1, 3, 2, 2], [1, 4, 2, 1], [1, 1, 3, 3],
    [1, 2, 3, 2], [1, 3, 3, 1], [1, 1, 4, 2], [1, 2, 4, 1], [1, 1, 5, 1],
    [2, 1, 1, 4], [2, 2, 1, 3], [2, 3, 1, 2], [2, 4, 1, 1], [2, 1, 2, 3],
    [2, 2, 2, 2], [2, 3, 2, 1], [2, 1, 3, 2], [2, 2, 3, 1], [2, 1, 4, 1],
    [3, 1, 1, 3], [3, 2, 1, 2], [3, 3, 1, 1], [3, 1, 2, 2], [3, 2, 2, 1],
    [3, 1, 3, 1], [4, 1, 1, 2], [4, 2, 1, 1], [4, 1, 2, 1], [5, 1, 1, 1],
];

pub fn encode_bc412(raw: &str, include_checksum: bool) -> Result<LinearEncoded, String> {
    let s = raw.trim().to_uppercase();
    if s.is_empty() {
        return Err("BC412 data cannot be empty".into());
    }
    let mut vals = Vec::with_capacity(s.len() + 1);
    for b in s.bytes() {
        let Some(pos) = BC412_CHARS.iter().position(|&c| c == b) else {
            return Err(format!(
                "Invalid BC412 character '{}' (allowed: 0-9 and A-Z except 'O')",
                b as char
            ));
        };
        vals.push(pos);
    }

    if include_checksum {
        // SEMI T1-95 BC412 Modulo-35 check calculation
        let mut odd_sum = 0usize;
        let mut even_sum = 0usize;
        for (i, &v) in vals.iter().rev().enumerate() {
            if i % 2 == 0 {
                even_sum += v;
            } else {
                odd_sum += v;
            }
        }
        let chk = (35 - ((odd_sum + 2 * even_sum) % 35)) % 35;
        vals.push(chk);
    }

    let mut modules = vec![1, 0, 0, 1, 0]; // Start: bar(1), space(2), bar(1), space(1)
    for v in vals {
        for &sp in &BC412_SPACES[v] {
            modules.push(1);
            for _ in 0..sp {
                modules.push(0);
            }
        }
    }
    modules.extend_from_slice(&[1, 0, 1]); // Stop: bar(1), space(1), bar(1)

    Ok(LinearEncoded {
        modules,
        quiet_zone_modules: 10,
        display_text: s.clone(),
        normalized: s,
        has_bearer_frame: false,
        warning: None,
    })
}

/// Encode Full ASCII (Extended) Code 39 using standard Code 39 shift pairs ($, %, /, +)
pub fn encode_code39_full_ascii(raw: &str, include_checksum: bool) -> Result<LinearEncoded, String> {
    if raw.is_empty() {
        return Err("Code-39 Full ASCII data cannot be empty".into());
    }
    let mut expanded = String::with_capacity(raw.len() * 2);
    for b in raw.bytes() {
        if b > 127 {
            return Err(format!("Code-39 Full ASCII supports 7-bit ASCII (0..127) only; invalid byte 0x{:02X}", b));
        }
        match b {
            0 => expanded.push_str("%U"),
            1..=26 => {
                expanded.push('$');
                expanded.push((b'A' + (b - 1)) as char);
            }
            27..=31 => {
                expanded.push('%');
                expanded.push((b'A' + (b - 27)) as char);
            }
            b' ' | b'-' | b'.' | b'0'..=b'9' | b'A'..=b'Z' => expanded.push(b as char),
            b'!'..=b',' | b'/' => {
                expanded.push('/');
                expanded.push((b'A' + (b - b'!')) as char);
            }
            b':' => expanded.push_str("/Z"),
            b';'..=b'?' => {
                expanded.push('%');
                expanded.push((b'F' + (b - b';')) as char);
            }
            b'@' => expanded.push_str("%V"),
            b'['..=b'_' => {
                expanded.push('%');
                expanded.push((b'K' + (b - b'[')) as char);
            }
            b'`' => expanded.push_str("%W"),
            b'a'..=b'z' => {
                expanded.push('+');
                expanded.push((b'A' + (b - b'a')) as char);
            }
            b'{'..=b'~' => {
                expanded.push('%');
                expanded.push((b'P' + (b - b'{')) as char);
            }
            127 => expanded.push_str("%T"),
            _ => unreachable!(),
        }
    }

    let mut enc = encode_code39(&expanded, include_checksum)?;
    enc.display_text = format!("*{}*", raw);
    enc.normalized = raw.to_string();
    Ok(enc)
}

// Code 11 (USD-8): 0-9, '-' and '*' start/stop
const CODE11_PATTERNS: [&str; 12] = [
    "11112", // 0
    "21112", // 1
    "12112", // 2
    "22111", // 3
    "11212", // 4
    "21211", // 5
    "12211", // 6
    "11122", // 7
    "21121", // 8
    "21111", // 9
    "11211", // - (10)
    "11221", // * (Start/Stop)
];

pub fn encode_code11(raw: &str, include_checksum: bool) -> Result<LinearEncoded, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("Code 11 data cannot be empty (allowed: 0-9 and '-')".into());
    }
    let mut vals: Vec<usize> = Vec::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '0'..='9' => vals.push((ch as u8 - b'0') as usize),
            '-' => vals.push(10),
            _ => return Err(format!("Invalid Code 11 character '{}' (allowed: 0-9 and '-')", ch)),
        }
    }
    if include_checksum {
        let mut c_sum = 0usize;
        for (idx, &v) in vals.iter().rev().enumerate() {
            c_sum += v * ((idx % 10) + 1);
        }
        vals.push(c_sum % 11);
        if s.len() > 10 {
            let mut k_sum = 0usize;
            for (idx, &v) in vals.iter().rev().enumerate() {
                k_sum += v * ((idx % 9) + 1);
            }
            vals.push(k_sum % 11);
        }
    }

    let mut modules = Vec::new();
    append_widths(&mut modules, CODE11_PATTERNS[11], true); // Start *
    for v in vals {
        modules.push(0);
        append_widths(&mut modules, CODE11_PATTERNS[v], true);
    }
    modules.push(0);
    append_widths(&mut modules, CODE11_PATTERNS[11], true); // Stop *

    Ok(LinearEncoded {
        modules,
        quiet_zone_modules: 10,
        display_text: s.to_string(),
        normalized: s.to_string(),
        has_bearer_frame: false,
        warning: None,
    })
}

// MSI / Plessey (numeric 0-9 with Modulo-10 Luhn checksum)
pub fn encode_msi(raw: &str, include_checksum: bool) -> Result<LinearEncoded, String> {
    if raw.chars().any(|c| !c.is_ascii_digit() && c != ' ' && c != '-') {
        return Err("MSI / Plessey accepts numeric digits (0-9) only".into());
    }
    let mut d = clean_digits(raw);
    if d.is_empty() {
        return Err("MSI / Plessey data cannot be empty".into());
    }
    let display_norm: String = d.iter().map(|&b| (b'0' + b) as char).collect();
    if include_checksum {
        let mut sum = 0u32;
        for (idx, &digit) in d.iter().rev().enumerate() {
            if idx % 2 == 0 {
                let doubled = (digit as u32) * 2;
                sum += if doubled >= 10 { doubled - 9 } else { doubled };
            } else {
                sum += digit as u32;
            }
        }
        let cd = ((10 - (sum % 10)) % 10) as u8;
        d.push(cd);
    }

    let mut modules = Vec::new();
    append_widths(&mut modules, "21", true); // Start
    for &digit in &d {
        for bit in (0..4).rev() {
            if (digit >> bit) & 1 == 1 {
                append_widths(&mut modules, "21", true);
            } else {
                append_widths(&mut modules, "12", true);
            }
        }
    }
    append_widths(&mut modules, "121", true); // Stop

    Ok(LinearEncoded {
        modules,
        quiet_zone_modules: 10,
        display_text: display_norm.clone(),
        normalized: display_norm,
        has_bearer_frame: false,
        warning: None,
    })
}

// Standard 2 of 5 / Industrial 2 of 5 (numeric 0-9, bars-only encoding)
pub fn encode_standard_2of5(raw: &str, include_checksum: bool) -> Result<LinearEncoded, String> {
    if raw.chars().any(|c| !c.is_ascii_digit() && c != ' ' && c != '-') {
        return Err("Standard 2 of 5 accepts numeric digits (0-9) only".into());
    }
    let mut d = clean_digits(raw);
    if d.is_empty() {
        return Err("Standard 2 of 5 data cannot be empty".into());
    }
    if include_checksum {
        let cd = gs1_mod10_check_digit(&d);
        d.push(cd);
    }
    let norm: String = d.iter().map(|&b| (b'0' + b) as char).collect();

    let mut modules = Vec::new();
    // Start: 3,1, 3,1, 1,1
    for &w in &[3usize, 3, 1] {
        for _ in 0..w {
            modules.push(1);
        }
        modules.push(0);
    }
    for &digit in &d {
        for &w in &ITF_WEIGHTS[digit as usize] {
            for _ in 0..w {
                modules.push(1);
            }
            modules.push(0);
        }
    }
    // Stop: 3,1, 1,1, 3
    modules.extend_from_slice(&[1, 1, 1, 0, 1, 0, 1, 1, 1]);

    Ok(LinearEncoded {
        modules,
        quiet_zone_modules: 10,
        display_text: norm.clone(),
        normalized: norm,
        has_bearer_frame: false,
        warning: None,
    })
}

fn telepen_push_byte(modules: &mut Vec<u8>, byte7: u8) {
    // 7 data bits LSB-first + even parity bit in MSB (bit 7)
    let parity = (byte7.count_ones() % 2) as u8;
    let b8 = (byte7 & 0x7F) | (parity << 7);
    let mut bits = [0u8; 8];
    for i in 0..8 {
        bits[i] = (b8 >> i) & 1;
    }

    let mut i = 0;
    while i < 8 {
        if bits[i] == 1 {
            modules.extend_from_slice(&[1, 0]);
            i += 1;
        } else if i + 1 < 8 && bits[i + 1] == 0 {
            modules.extend_from_slice(&[1, 1, 1, 0]);
            i += 2;
        } else {
            // '0' followed by one or more '1's, terminated by '0'
            let mut ones = 0usize;
            let mut j = i + 1;
            while j < 8 && bits[j] == 1 {
                ones += 1;
                j += 1;
            }
            if ones == 1 {
                modules.extend_from_slice(&[1, 1, 1, 0, 0, 0]);
            } else {
                modules.extend_from_slice(&[1, 1, 1, 0]);
                for _ in 0..(ones - 2) {
                    modules.extend_from_slice(&[1, 0]);
                }
                modules.extend_from_slice(&[1, 0, 0, 0]);
            }
            i = j + 1; // consume closing '0'
        }
    }
}

// Telepen (Full 7-bit ASCII with even-parity bit & Modulo-127 checksum)
pub fn encode_telepen(raw: &str) -> Result<LinearEncoded, String> {
    if raw.is_empty() {
        return Err("Telepen data cannot be empty".into());
    }
    let mut sum: u32 = 0;
    for b in raw.bytes() {
        if b > 127 {
            return Err(format!("Telepen supports 7-bit ASCII (0..127) only; invalid byte 0x{:02X}", b));
        }
        sum += b as u32;
    }
    let chk = ((127 - (sum % 127)) % 127) as u8;

    let mut modules = Vec::with_capacity((raw.len() + 3) * 16);
    telepen_push_byte(&mut modules, b'_'); // Start '_' (0x5F)
    for b in raw.bytes() {
        telepen_push_byte(&mut modules, b);
    }
    telepen_push_byte(&mut modules, chk);
    telepen_push_byte(&mut modules, b'z'); // Stop 'z' (0x7A)
    // Trim trailing space after stop
    if modules.last() == Some(&0) {
        modules.pop();
    }

    Ok(LinearEncoded {
        modules,
        quiet_zone_modules: 10,
        display_text: raw.to_string(),
        normalized: raw.to_string(),
        has_bearer_frame: false,
        warning: None,
    })
}

pub fn fix_industrial_data(symbology: &str, raw: &str, code_set: &str) -> Option<String> {
    match symbology {
        "code-128" => {
            if code_set == "C" {
                let mut d = clean_digits(raw);
                if d.is_empty() {
                    return Some("06965099".into());
                }
                if d.len() % 2 != 0 {
                    d.insert(0, 0);
                }
                Some(d.iter().map(|&b| (b'0' + b) as char).collect())
            } else {
                let cleaned: String = raw.chars().filter(|&c| (c as u32) <= 127).collect();
                Some(if cleaned.is_empty() { "0696-S509989".into() } else { cleaned })
            }
        }
        "gs1-128" => {
            let mut d = clean_digits(raw);
            if d.is_empty() {
                return Some("(01)98898765432106".into());
            }
            if d.starts_with(&[0, 1]) && d.len() >= 15 {
                d = d[2..15].to_vec();
            } else {
                while d.len() < 13 {
                    d.insert(0, 0);
                }
                d.truncate(13);
            }
            let cd = gs1_mod10_check_digit(&d);
            d.push(cd);
            let s: String = d.iter().map(|&b| (b'0' + b) as char).collect();
            Some(format!("(01){}", s))
        }
        "code-39" => {
            let cleaned: String = raw
                .to_uppercase()
                .chars()
                .filter(|c| CODE39_CHARS.contains(&(*c as u8)))
                .collect();
            Some(if cleaned.is_empty() { "BARCODE".into() } else { cleaned })
        }
        "code-39-ascii" => {
            let cleaned: String = raw.chars().filter(|&c| (c as u32) <= 127).collect();
            Some(if cleaned.is_empty() { "Code-39 Full".into() } else { cleaned })
        }
        "code-11" => {
            let cleaned: String = raw.chars().filter(|c| c.is_ascii_digit() || *c == '-').collect();
            Some(if cleaned.is_empty() { "12345-6789".into() } else { cleaned })
        }
        "msi" | "standard-2of5" => {
            let cleaned: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
            Some(if cleaned.is_empty() { "12345678".into() } else { cleaned })
        }
        "telepen" => {
            let cleaned: String = raw.chars().filter(|&c| (c as u32) <= 127).collect();
            Some(if cleaned.is_empty() { "Telepen123".into() } else { cleaned })
        }
        "code-93" => {
            let cleaned: String = raw.chars().filter(|&c| (c as u32) <= 127).collect();
            Some(if cleaned.is_empty() { "0696-S655677".into() } else { cleaned })
        }
        "codabar" => {
            let inner: String = raw
                .to_uppercase()
                .chars()
                .filter(|c| b"0123456789-$:/.+".contains(&(*c as u8)))
                .collect();
            let body = if inner.is_empty() { "1234567890" } else { &inner };
            Some(format!("A{}B", body))
        }
        "interleaved-2of5" => {
            let mut d = clean_digits(raw);
            if d.is_empty() {
                return Some("123456".into());
            }
            if d.len() % 2 != 0 {
                d.insert(0, 0);
            }
            Some(d.iter().map(|&b| (b'0' + b) as char).collect())
        }
        "itf-14" => {
            let mut d = clean_digits(raw);
            if d.is_empty() {
                return Some("12345678901231".into());
            }
            while d.len() < 13 {
                d.insert(0, 0);
            }
            d.truncate(13);
            let cd = gs1_mod10_check_digit(&d);
            d.push(cd);
            Some(d.iter().map(|&b| (b'0' + b) as char).collect())
        }
        "pharmacode" => {
            let d: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
            let n = d.parse::<u32>().unwrap_or(12345).clamp(3, 131070);
            Some(n.to_string())
        }
        "bc412" => {
            let cleaned: String = raw
                .to_uppercase()
                .replace('O', "0")
                .chars()
                .filter(|c| BC412_CHARS.contains(&(*c as u8)))
                .collect();
            Some(if cleaned.is_empty() { "0000000".into() } else { cleaned })
        }
        _ => None,
    }
}
