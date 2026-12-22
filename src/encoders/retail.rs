/// Retail 1D Symbologies (ISO/IEC 15420):
/// EAN-13, EAN-8, UPC-A, UPC-E, ISBN-13, National Drug Code (NDC), plus EAN-2 / EAN-5 Add-ons.

const L_CODES: [&str; 10] = [
    "0001101", "0011001", "0010011", "0111101", "0100011",
    "0110001", "0101111", "0111011", "0110111", "0001011",
];

const G_CODES: [&str; 10] = [
    "0100111", "0110011", "0011011", "0100001", "0011101",
    "0111001", "0000101", "0010001", "0001001", "0010111",
];

const R_CODES: [&str; 10] = [
    "1110010", "1100110", "1101100", "1000010", "1011100",
    "1001110", "1010000", "1000100", "1001000", "1110100",
];

const EAN13_PARITY: [&str; 10] = [
    "LLLLLL", "LLGLGG", "LLGGLG", "LLGGGL", "LGLLGG",
    "LGGLLG", "LGGGLL", "LGLGLG", "LGLGGL", "LGGLGL",
];

// UPC-E parity for Number System 0 (1 = G/even, 0 = L/odd) indexed by check digit 0..9
const UPCE_NS0_PARITY: [&str; 10] = [
    "GGGLLL", "GGLGLL", "GGLLGL", "GGLLLG", "GLGGLL",
    "GLLGGL", "GLLLGG", "GLGLGL", "GLGLLG", "GLLGLG",
];

const EAN5_PARITY: [&str; 10] = [
    "GGLLL", "GLGLL", "GLLGL", "GLLLG", "LGGLL",
    "LLGGL", "LLLGG", "LGLGL", "LGLLG", "LLGLG",
];

#[derive(Debug, Clone)]
pub struct RetailTextSlot {
    pub text: String,
    pub center_module: f64,
    pub scale: f64,
    pub above: bool,
}

#[derive(Debug, Clone)]
pub struct RetailEncoded {
    /// Each module: 0 = space, 1 = normal bar, 2 = long guard bar, 3 = addon bar (shifted down below addon text)
    pub modules: Vec<u8>,
    pub left_margin_modules: usize,
    pub right_margin_modules: usize,
    pub text_slots: Vec<RetailTextSlot>,
    pub top_header: Option<String>,
    pub normalized: String,
    pub warning: Option<String>,
}

/// Standard GS1 Modulo-10 check digit for any numeric payload (without check digit).
/// Weights alternate 3, 1 from right to left.
pub fn gs1_mod10_check_digit(digits: &[u8]) -> u8 {
    let mut sum: u32 = 0;
    for (idx, &d) in digits.iter().rev().enumerate() {
        let w = if idx % 2 == 0 { 3 } else { 1 };
        sum += (d as u32) * w;
    }
    ((10 - (sum % 10)) % 10) as u8
}

pub fn clean_digits(s: &str) -> Vec<u8> {
    s.chars()
        .filter(|c| c.is_ascii_digit())
        .map(|c| (c as u8) - b'0')
        .collect()
}

pub fn fix_retail_data(symbology: &str, raw: &str) -> Option<String> {
    let mut d = clean_digits(raw);
    match symbology {
        "ean-13" => {
            if d.is_empty() {
                return Some("8857200707558".into());
            }
            if d.len() < 12 {
                while d.len() < 12 {
                    d.insert(0, 0);
                }
            } else if d.len() > 12 {
                d.truncate(12);
            }
            let cd = gs1_mod10_check_digit(&d);
            d.push(cd);
            Some(digits_to_string(&d))
        }
        "ean-8" => {
            if d.is_empty() {
                return Some("12345670".into());
            }
            while d.len() < 7 {
                d.insert(0, 0);
            }
            d.truncate(7);
            let cd = gs1_mod10_check_digit(&d);
            d.push(cd);
            Some(digits_to_string(&d))
        }
        "upc-a" => {
            if d.is_empty() {
                return Some("123456789012".into());
            }
            while d.len() < 11 {
                d.insert(0, 0);
            }
            d.truncate(11);
            let cd = gs1_mod10_check_digit(&d);
            d.push(cd);
            Some(digits_to_string(&d))
        }
        "upc-e" => {
            if d.is_empty() {
                return Some("00123457".into());
            }
            let ns = if d.len() >= 7 && (d[0] == 0 || d[0] == 1) {
                d[0]
            } else {
                0
            };
            let six = if d.len() >= 7 {
                d[1..7].to_vec()
            } else {
                let mut v = d;
                while v.len() < 6 {
                    v.push(0);
                }
                v.truncate(6);
                v
            };
            let upca11 = expand_upce_to_upca11(ns, &six);
            let cd = gs1_mod10_check_digit(&upca11);
            let mut out = vec![ns];
            out.extend_from_slice(&six);
            out.push(cd);
            Some(digits_to_string(&out))
        }
        "isbn-13" => {
            // Convert ISBN-10 to ISBN-13 if 9 or 10 digits without 978/979
            if (d.len() == 9 || d.len() == 10) && !(d.starts_with(&[9, 7, 8]) || d.starts_with(&[9, 7, 9])) {
                let mut v = vec![9, 7, 8];
                v.extend_from_slice(&d[..9]);
                let cd = gs1_mod10_check_digit(&v);
                v.push(cd);
                let s = digits_to_string(&v);
                return Some(format!("{}-{}{}{}{}{}{}{}{}{}-{}", &s[0..3], &s[3..4], &s[4..5], &s[5..6], &s[6..7], &s[7..8], &s[8..9], &s[9..10], &s[10..11], &s[11..12], &s[12..13]));
            }
            if !d.starts_with(&[9, 7, 8]) && !d.starts_with(&[9, 7, 9]) {
                let mut v = vec![9, 7, 8];
                v.extend(d);
                d = v;
            }
            while d.len() < 12 {
                d.push(0);
            }
            d.truncate(12);
            let cd = gs1_mod10_check_digit(&d);
            d.push(cd);
            let s = digits_to_string(&d);
            Some(format!("{}-{}-{}", &s[0..3], &s[3..12], &s[12..13]))
        }
        "ndc" => {
            while d.len() < 10 {
                d.insert(0, 0);
            }
            if d.len() == 13 && d[0] == 0 && d[1] == 3 {
                d = d[2..12].to_vec();
            } else if d.len() > 10 {
                d.truncate(10);
            }
            let s = digits_to_string(&d);
            Some(format!("{}-{}-{}", &s[0..4], &s[4..8], &s[8..10]))
        }
        _ => None,
    }
}

fn digits_to_string(d: &[u8]) -> String {
    d.iter().map(|&b| (b'0' + b) as char).collect()
}

fn push_bits(modules: &mut Vec<u8>, pattern: &str, bar_kind: u8) {
    for ch in pattern.chars() {
        modules.push(if ch == '1' { bar_kind } else { 0 });
    }
}

fn encode_addon(modules: &mut Vec<u8>, text_slots: &mut Vec<RetailTextSlot>, addon_raw: &str) -> Result<(), String> {
    let ad = clean_digits(addon_raw);
    if ad.is_empty() {
        return Ok(());
    }
    if ad.len() != 2 && ad.len() != 5 {
        return Err("Supplemental add-on must be 2 or 5 digits".into());
    }
    // 9-module quiet gap between primary symbol and supplemental symbol
    for _ in 0..9 {
        modules.push(0);
    }
    let start_mod = modules.len();
    // Start guard for addon: 1011
    push_bits(modules, "1011", 3);

    if ad.len() == 2 {
        let val = (ad[0] * 10 + ad[1]) % 4;
        let par = match val {
            0 => ['L', 'L'],
            1 => ['L', 'G'],
            2 => ['G', 'L'],
            _ => ['G', 'G'],
        };
        for i in 0..2 {
            if i > 0 {
                push_bits(modules, "01", 3);
            }
            let code = if par[i] == 'L' { L_CODES[ad[i] as usize] } else { G_CODES[ad[i] as usize] };
            push_bits(modules, code, 3);
        }
    } else {
        let chk = ((ad[0] as u32 * 3 + ad[1] as u32 * 9 + ad[2] as u32 * 3 + ad[3] as u32 * 9 + ad[4] as u32 * 3) % 10) as usize;
        let par: Vec<char> = EAN5_PARITY[chk].chars().collect();
        for i in 0..5 {
            if i > 0 {
                push_bits(modules, "01", 3);
            }
            let code = if par[i] == 'L' { L_CODES[ad[i] as usize] } else { G_CODES[ad[i] as usize] };
            push_bits(modules, code, 3);
        }
    }
    let end_mod = modules.len();
    text_slots.push(RetailTextSlot {
        text: digits_to_string(&ad),
        center_module: (start_mod + end_mod) as f64 / 2.0,
        scale: 0.9,
        above: true,
    });
    Ok(())
}

pub fn encode_ean13(raw: &str, addon: &str, light_margin: bool) -> Result<RetailEncoded, String> {
    if raw.chars().any(|c| !c.is_ascii_digit() && c != ' ' && c != '-') {
        return Err("EAN-13 accepts numeric digits only (12 or 13 digits)".into());
    }
    let mut d = clean_digits(raw);
    let mut warning = None;
    if d.len() == 12 {
        let cd = gs1_mod10_check_digit(&d);
        d.push(cd);
        warning = Some(format!("Calculated EAN-13 check digit '{}' -> encoded {}", cd, digits_to_string(&d)));
    } else if d.len() == 13 {
        let expected = gs1_mod10_check_digit(&d[..12]);
        if d[12] != expected {
            return Err(format!(
                "Invalid EAN-13 check digit: got {}, expected {}",
                d[12], expected
            ));
        }
    } else {
        return Err(format!("EAN-13 requires 12 or 13 digits (got {})", d.len()));
    }

    let mut modules = Vec::with_capacity(160);
    push_bits(&mut modules, "101", 2); // Left guard (modules 0..3)
    let parity: Vec<char> = EAN13_PARITY[d[0] as usize].chars().collect();
    for i in 0..6 {
        let digit = d[i + 1] as usize;
        let pat = if parity[i] == 'L' { L_CODES[digit] } else { G_CODES[digit] };
        push_bits(&mut modules, pat, 1);
    }
    push_bits(&mut modules, "01010", 2); // Center guard (modules 45..50)
    for i in 0..6 {
        let digit = d[i + 7] as usize;
        push_bits(&mut modules, R_CODES[digit], 1);
    }
    push_bits(&mut modules, "101", 2); // Right guard (modules 92..95)

    let s = digits_to_string(&d);
    let mut text_slots = vec![
        RetailTextSlot {
            text: s[0..1].to_string(),
            center_module: -6.0,
            scale: 1.0,
            above: false,
        },
        RetailTextSlot {
            text: s[1..7].to_string(),
            center_module: 24.0,
            scale: 1.0,
            above: false,
        },
        RetailTextSlot {
            text: s[7..13].to_string(),
            center_module: 71.0,
            scale: 1.0,
            above: false,
        },
    ];
    if light_margin && clean_digits(addon).is_empty() {
        text_slots.push(RetailTextSlot {
            text: ">".into(),
            center_module: 99.5,
            scale: 1.0,
            above: false,
        });
    }

    if !addon.trim().is_empty() {
        if let Err(e) = encode_addon(&mut modules, &mut text_slots, addon) {
            warning = Some(e);
        }
    }

    Ok(RetailEncoded {
        modules,
        left_margin_modules: 11,
        right_margin_modules: 7,
        text_slots,
        top_header: None,
        normalized: s,
        warning,
    })
}

pub fn encode_isbn13(raw: &str, addon: &str, light_margin: bool) -> Result<RetailEncoded, String> {
    let d = clean_digits(raw);
    if d.len() < 12 || (!d.starts_with(&[9, 7, 8]) && !d.starts_with(&[9, 7, 9])) {
        return Err("ISBN-13 must start with 978 or 979 and contain 12 or 13 digits".into());
    }
    let digits_str = digits_to_string(&d);
    let mut enc = encode_ean13(&digits_str, addon, light_margin)?;
    let formatted_isbn = if raw.contains('-') && d.len() == 13 {
        format!("ISBN-13: {}", raw.trim())
    } else {
        let n = &enc.normalized;
        format!("ISBN-13: {}-{}-{}", &n[0..3], &n[3..12], &n[12..13])
    };
    enc.top_header = Some(formatted_isbn);
    Ok(enc)
}

pub fn encode_ndc(raw: &str, light_margin: bool) -> Result<RetailEncoded, String> {
    let mut d = clean_digits(raw);
    // NDC is 10 digits encoded inside US Drug EAN-13 with "03" prefix + 10 NDC digits + Mod-10 check
    let ndc10 = if d.len() == 10 {
        d.clone()
    } else if d.len() == 12 && d[0] == 0 && d[1] == 3 {
        d[2..12].to_vec()
    } else if d.len() == 13 && d[0] == 0 && d[1] == 3 {
        let exp = gs1_mod10_check_digit(&d[..12]);
        if d[12] != exp {
            return Err(format!("Invalid NDC check digit: got {}, expected {}", d[12], exp));
        }
        d.drain(2..12).collect()
    } else {
        return Err("National Drug Code requires 10 NDC digits (e.g. 0000-0000-00)".into());
    };

    let mut ean12 = vec![0, 3];
    ean12.extend_from_slice(&ndc10);
    let cd = gs1_mod10_check_digit(&ean12);
    ean12.push(cd);
    let ean_str = digits_to_string(&ean12);
    let mut enc = encode_ean13(&ean_str, "", light_margin)?;
    let ndc_s = digits_to_string(&ndc10);
    let formatted = format!("N 3 {}-{}-{} {}", &ndc_s[0..4], &ndc_s[4..8], &ndc_s[8..10], cd);
    enc.text_slots = vec![RetailTextSlot {
        text: formatted,
        center_module: 47.5,
        scale: 0.82,
        above: false,
    }];
    Ok(enc)
}

pub fn encode_ean8(raw: &str, light_margin: bool) -> Result<RetailEncoded, String> {
    if raw.chars().any(|c| !c.is_ascii_digit() && c != ' ' && c != '-') {
        return Err("EAN-8 accepts numeric digits only (7 or 8 digits)".into());
    }
    let mut d = clean_digits(raw);
    let mut warning = None;
    if d.len() == 7 {
        let cd = gs1_mod10_check_digit(&d);
        d.push(cd);
        warning = Some(format!("Calculated EAN-8 check digit '{}' -> encoded {}", cd, digits_to_string(&d)));
    } else if d.len() == 8 {
        let exp = gs1_mod10_check_digit(&d[..7]);
        if d[7] != exp {
            return Err(format!("Invalid EAN-8 check digit: got {}, expected {}", d[7], exp));
        }
    } else {
        return Err(format!("EAN-8 requires 7 or 8 digits (got {})", d.len()));
    }

    let mut modules = Vec::with_capacity(70);
    push_bits(&mut modules, "101", 2);
    for i in 0..4 {
        push_bits(&mut modules, L_CODES[d[i] as usize], 1);
    }
    push_bits(&mut modules, "01010", 2);
    for i in 4..8 {
        push_bits(&mut modules, R_CODES[d[i] as usize], 1);
    }
    push_bits(&mut modules, "101", 2);

    let s = digits_to_string(&d);
    let mut text_slots = vec![
        RetailTextSlot {
            text: s[0..4].to_string(),
            center_module: 17.0,
            scale: 1.0,
            above: false,
        },
        RetailTextSlot {
            text: s[4..8].to_string(),
            center_module: 50.0,
            scale: 1.0,
            above: false,
        },
    ];
    if light_margin {
        text_slots.push(RetailTextSlot {
            text: "<".into(),
            center_module: -4.5,
            scale: 1.0,
            above: false,
        });
        text_slots.push(RetailTextSlot {
            text: ">".into(),
            center_module: 71.5,
            scale: 1.0,
            above: false,
        });
    }

    Ok(RetailEncoded {
        modules,
        left_margin_modules: 7,
        right_margin_modules: 7,
        text_slots,
        top_header: None,
        normalized: s,
        warning,
    })
}

pub fn encode_upca(raw: &str, addon: &str, light_margin: bool) -> Result<RetailEncoded, String> {
    if raw.chars().any(|c| !c.is_ascii_digit() && c != ' ' && c != '-') {
        return Err("UPC-A accepts numeric digits only (11 or 12 digits)".into());
    }
    let mut d = clean_digits(raw);
    let mut warning = None;
    if d.len() == 11 {
        let cd = gs1_mod10_check_digit(&d);
        d.push(cd);
        warning = Some(format!("Calculated UPC-A check digit '{}' -> encoded {}", cd, digits_to_string(&d)));
    } else if d.len() == 12 {
        let exp = gs1_mod10_check_digit(&d[..11]);
        if d[11] != exp {
            return Err(format!("Invalid UPC-A check digit: got {}, expected {}", d[11], exp));
        }
    } else {
        return Err(format!("UPC-A requires 11 or 12 digits (got {})", d.len()));
    }

    let mut modules = Vec::with_capacity(160);
    // In UPC-A, start guard (3) + first digit (7) are rendered as long bars (10 modules),
    // center guard (5) as long bars, and last digit (7) + end guard (3) as long bars!
    push_bits(&mut modules, "101", 2);
    push_bits(&mut modules, L_CODES[d[0] as usize], 2);
    for i in 1..6 {
        push_bits(&mut modules, L_CODES[d[i] as usize], 1);
    }
    push_bits(&mut modules, "01010", 2);
    for i in 6..11 {
        push_bits(&mut modules, R_CODES[d[i] as usize], 1);
    }
    push_bits(&mut modules, R_CODES[d[11] as usize], 2);
    push_bits(&mut modules, "101", 2);

    let s = digits_to_string(&d);
    let mut text_slots = vec![
        RetailTextSlot {
            text: s[0..1].to_string(),
            center_module: -4.5,
            scale: 0.85,
            above: false,
        },
        RetailTextSlot {
            text: s[1..6].to_string(),
            center_module: 27.5,
            scale: 1.0,
            above: false,
        },
        RetailTextSlot {
            text: s[6..11].to_string(),
            center_module: 67.5,
            scale: 1.0,
            above: false,
        },
        RetailTextSlot {
            text: s[11..12].to_string(),
            center_module: 99.5,
            scale: 0.85,
            above: false,
        },
    ];
    if light_margin && clean_digits(addon).is_empty() {
        text_slots.push(RetailTextSlot {
            text: "<".into(),
            center_module: -8.0,
            scale: 0.85,
            above: false,
        });
        text_slots.push(RetailTextSlot {
            text: ">".into(),
            center_module: 103.0,
            scale: 0.85,
            above: false,
        });
    }

    if !addon.trim().is_empty() {
        if let Err(e) = encode_addon(&mut modules, &mut text_slots, addon) {
            warning = Some(e);
        }
    }

    Ok(RetailEncoded {
        modules,
        left_margin_modules: 9,
        right_margin_modules: 9,
        text_slots,
        top_header: None,
        normalized: s,
        warning,
    })
}

fn expand_upce_to_upca11(ns: u8, e: &[u8]) -> Vec<u8> {
    // e has length 6
    let last = e[5];
    match last {
        0..=2 => vec![ns, e[0], e[1], last, 0, 0, 0, 0, e[2], e[3], e[4]],
        3 => vec![ns, e[0], e[1], e[2], 0, 0, 0, 0, 0, e[3], e[4]],
        4 => vec![ns, e[0], e[1], e[2], e[3], 0, 0, 0, 0, 0, e[4]],
        _ => vec![ns, e[0], e[1], e[2], e[3], e[4], 0, 0, 0, 0, last],
    }
}

pub fn encode_upce(raw: &str, addon: &str, light_margin: bool) -> Result<RetailEncoded, String> {
    if raw.chars().any(|c| !c.is_ascii_digit() && c != ' ' && c != '-') {
        return Err("UPC-E accepts numeric digits only (6, 7, or 8 digits)".into());
    }
    let d = clean_digits(raw);
    let mut warning = None;
    let (ns, six, cd) = match d.len() {
        6 => {
            if d[5] == 3 && d[2] <= 2 {
                return Err("Invalid UPC-E form: when the 6th digit is 3, the 3rd digit must be 3-9".into());
            }
            let upca11 = expand_upce_to_upca11(0, &d);
            let cd = gs1_mod10_check_digit(&upca11);
            warning = Some(format!("Applied Number System 0 and check digit '{}' -> encoded 0{}{}", cd, digits_to_string(&d), cd));
            (0u8, d, cd)
        }
        7 => {
            if d[0] != 0 && d[0] != 1 {
                return Err("UPC-E number system (first digit) must be 0 or 1".into());
            }
            let six = d[1..7].to_vec();
            if six[5] == 3 && six[2] <= 2 {
                return Err("Invalid UPC-E form: when the last data digit is 3, the 3rd data digit must be 3-9".into());
            }
            let upca11 = expand_upce_to_upca11(d[0], &six);
            let cd = gs1_mod10_check_digit(&upca11);
            warning = Some(format!("Calculated UPC-E check digit '{}' -> encoded {}{}{}", cd, d[0], digits_to_string(&six), cd));
            (d[0], six, cd)
        }
        8 => {
            if d[0] != 0 && d[0] != 1 {
                return Err("UPC-E number system (first digit) must be 0 or 1".into());
            }
            let six = d[1..7].to_vec();
            if six[5] == 3 && six[2] <= 2 {
                return Err("Invalid UPC-E form: when the 6th data digit is 3, the 3rd data digit must be 3-9".into());
            }
            let upca11 = expand_upce_to_upca11(d[0], &six);
            let exp = gs1_mod10_check_digit(&upca11);
            if d[7] != exp {
                return Err(format!("Invalid UPC-E check digit: got {}, expected {}", d[7], exp));
            }
            (d[0], six, exp)
        }
        _ => return Err(format!("UPC-E requires 6, 7, or 8 digits (got {})", d.len())),
    };

    let mut modules = Vec::with_capacity(110);
    push_bits(&mut modules, "101", 2);
    let par_base: Vec<char> = UPCE_NS0_PARITY[cd as usize].chars().collect();
    for i in 0..6 {
        let mut p = par_base[i];
        if ns == 1 {
            p = if p == 'G' { 'L' } else { 'G' };
        }
        let code = if p == 'L' { L_CODES[six[i] as usize] } else { G_CODES[six[i] as usize] };
        push_bits(&mut modules, code, 1);
    }
    push_bits(&mut modules, "010101", 2); // 6-module right guard

    let six_s = digits_to_string(&six);
    let norm = format!("{}{}{}", ns, six_s, cd);
    let mut text_slots = vec![
        RetailTextSlot {
            text: ns.to_string(),
            center_module: -4.5,
            scale: 0.85,
            above: false,
        },
        RetailTextSlot {
            text: six_s,
            center_module: 24.0,
            scale: 1.0,
            above: false,
        },
        RetailTextSlot {
            text: cd.to_string(),
            center_module: 55.5,
            scale: 0.85,
            above: false,
        },
    ];
    if light_margin && clean_digits(addon).is_empty() {
        text_slots.push(RetailTextSlot {
            text: ">".into(),
            center_module: 59.0,
            scale: 0.85,
            above: false,
        });
    }
    if !addon.trim().is_empty() {
        if let Err(e) = encode_addon(&mut modules, &mut text_slots, addon) {
            warning = Some(e);
        }
    }

    Ok(RetailEncoded {
        modules,
        left_margin_modules: 9,
        right_margin_modules: 7,
        text_slots,
        top_header: None,
        normalized: norm,
        warning,
    })
}
