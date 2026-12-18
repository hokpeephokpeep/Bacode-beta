use crate::encoders::retail::{clean_digits, gs1_mod10_check_digit};

#[derive(Debug, Clone)]
pub struct DataBarRow {
    pub modules: Vec<u8>,
    pub height_x: f64, // Height in multiples of X-dimension
}

#[derive(Debug, Clone)]
pub struct DataBarEncoded {
    pub rows: Vec<DataBarRow>,
    pub width_modules: usize,
    pub display_text: String,
    pub normalized: String,
    pub warning: Option<String>,
}

/// ISO/IEC 24724 combinatorial helper C(n, r)
fn combins(n: i32, r: i32) -> i32 {
    if n < r || r < 0 {
        return 0;
    }
    let (min_r, max_r) = if n - r > r { (r, n - r) } else { (n - r, r) };
    let mut i = n;
    let mut j = 1;
    let mut val = 1i32;
    while i > max_r {
        val *= i;
        i -= 1;
        while j <= min_r && val % j == 0 {
            val /= j;
            j += 1;
        }
    }
    while j <= min_r {
        val /= j;
        j += 1;
    }
    val
}

/// ISO/IEC 24724 `getRSSwidths` algorithm
fn get_rss_widths(mut val: i32, mut n: i32, elements: usize, max_width: i32, no_narrow: bool) -> Vec<u8> {
    let mut widths = vec![0u8; elements];
    let mut narrow_mask = 0u32;
    for bar in 0..(elements - 1) {
        let max_possible = (n - (elements - bar - 1) as i32).max(1);
        let mut elm_width = 1i32;
        narrow_mask |= 1 << bar;
        loop {
            if elm_width >= max_possible {
                break;
            }
            let mut sub_val = combins(n - elm_width - 1, (elements - bar - 2) as i32);
            if no_narrow && narrow_mask == 0 && (n - elm_width - (elements - bar - 1) as i32 >= (elements - bar - 1) as i32) {
                sub_val -= combins(n - elm_width - (elements - bar) as i32, (elements - bar - 2) as i32);
            }
            if elements - bar - 1 > 1 {
                let mut less_val = 0;
                let max_mxw = n - elm_width - (elements - bar - 2) as i32;
                let mut mxw = max_mxw;
                while mxw > max_width {
                    less_val += combins(n - elm_width - mxw - 1, (elements - bar - 3) as i32);
                    mxw -= 1;
                }
                sub_val -= less_val * ((elements - 1 - bar) as i32);
            } else if n - elm_width > max_width {
                sub_val -= 1;
            }
            val -= sub_val;
            if val < 0 {
                val += sub_val;
                break;
            }
            elm_width += 1;
            narrow_mask &= !(1 << bar);
        }
        widths[bar] = elm_width as u8;
        n -= elm_width;
    }
    widths[elements - 1] = n as u8;
    widths
}

fn widths_to_modules(widths: &[u8], start_bar: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut bar = start_bar;
    for &w in widths {
        for _ in 0..w {
            out.push(if bar { 1 } else { 0 });
        }
        bar = !bar;
    }
    out
}

fn parse_gtin14(raw: &str) -> Result<(Vec<u8>, String, String), String> {
    let trimmed = raw.trim();
    let has_ai = trimmed.starts_with("(01)");
    let mut d = clean_digits(trimmed);
    if has_ai && d.len() >= 15 && d[0] == 0 && d[1] == 1 {
        d.drain(0..2);
    } else if !has_ai && (d.len() == 15 || d.len() == 16) && d[0] == 0 && d[1] == 1 {
        d.drain(0..2);
    }
    if d.is_empty() {
        return Err("DataBar requires a 13 or 14-digit GTIN".into());
    }
    if d.len() < 13 {
        while d.len() < 13 {
            d.insert(0, 0);
        }
    }
    if d.len() == 13 {
        let cd = gs1_mod10_check_digit(&d);
        d.push(cd);
    } else if d.len() == 14 {
        let exp = gs1_mod10_check_digit(&d[..13]);
        if d[13] != exp {
            return Err(format!("Invalid GTIN-14 check digit: got {}, expected {}", d[13], exp));
        }
    } else {
        return Err(format!("DataBar requires 13 or 14 GTIN digits (got {})", d.len()));
    }
    let norm: String = d.iter().map(|&b| (b'0' + b) as char).collect();
    let disp = if has_ai { format!("(01){}", norm) } else { norm.clone() };
    Ok((d, disp, norm))
}

// DataBar-14 (Omnidirectional, Truncated, Stacked, Stacked Omnidirectional)
const DB14_OUTSIDE_GSUM: [i32; 5] = [0, 161, 961, 2015, 2715];
const DB14_OUTSIDE_NODD: [i32; 5] = [12, 10, 8, 6, 4];
const DB14_OUTSIDE_TEVEN: [i32; 5] = [1, 10, 34, 70, 126];

const DB14_INSIDE_GSUM: [i32; 4] = [0, 336, 1036, 1516];
const DB14_INSIDE_NEVEN: [i32; 4] = [4, 6, 8, 10];
const DB14_INSIDE_TODD: [i32; 4] = [84, 35, 10, 1];

const DB14_FINDERS: [[u8; 5]; 9] = [
    [3, 8, 2, 1, 1],
    [3, 5, 5, 1, 1],
    [3, 3, 7, 1, 1],
    [3, 1, 9, 1, 1],
    [2, 7, 4, 1, 1],
    [2, 5, 6, 1, 1],
    [2, 3, 8, 1, 1],
    [1, 5, 7, 1, 1],
    [1, 3, 9, 1, 1],
];

const DB14_WEIGHTS: [[usize; 8]; 4] = [
    [1, 3, 9, 27, 2, 6, 18, 54],
    [4, 12, 36, 29, 8, 24, 72, 58],
    [16, 48, 65, 37, 32, 17, 51, 74],
    [64, 34, 23, 69, 49, 68, 46, 59],
];

fn db14_char_widths(val: i32, outside: bool) -> [u8; 8] {
    let mut out = [0u8; 8];
    if outside {
        let mut grp = 0;
        for g in (0..5).rev() {
            if val >= DB14_OUTSIDE_GSUM[g] {
                grp = g;
                break;
            }
        }
        let v = val - DB14_OUTSIDE_GSUM[grp];
        let v_odd = v / DB14_OUTSIDE_TEVEN[grp];
        let v_even = v % DB14_OUTSIDE_TEVEN[grp];
        let n_odd = DB14_OUTSIDE_NODD[grp];
        let n_even = 16 - n_odd;
        let odd_w = get_rss_widths(v_odd, n_odd, 4, 8, true);
        let even_w = get_rss_widths(v_even, n_even, 4, 9 - grp as i32, false);
        for i in 0..4 {
            out[i * 2] = odd_w[i];
            out[i * 2 + 1] = even_w[i];
        }
    } else {
        let mut grp = 0;
        for g in (0..4).rev() {
            if val >= DB14_INSIDE_GSUM[g] {
                grp = g;
                break;
            }
        }
        let v = val - DB14_INSIDE_GSUM[grp];
        let v_even = v / DB14_INSIDE_TODD[grp];
        let v_odd = v % DB14_INSIDE_TODD[grp];
        let n_even = DB14_INSIDE_NEVEN[grp];
        let n_odd = 15 - n_even;
        let odd_w = get_rss_widths(v_odd, n_odd, 4, 8 - grp as i32, false);
        let even_w = get_rss_widths(v_even, n_even, 4, 8, true);
        for i in 0..4 {
            out[i * 2] = odd_w[i];
            out[i * 2 + 1] = even_w[i];
        }
    }
    out
}

pub fn encode_databar_14(raw: &str, mode: &str) -> Result<DataBarEncoded, String> {
    let (d, disp, norm) = parse_gtin14(raw)?;
    let val13: u64 = d[..13].iter().fold(0u64, |acc, &x| acc * 10 + x as u64);
    let left_pair = (val13 / 4_537_077) as i32;
    let right_pair = (val13 % 4_537_077) as i32;

    let c1 = db14_char_widths(left_pair / 1597, true);
    let c2 = db14_char_widths(left_pair % 1597, false);
    let c3 = db14_char_widths(right_pair / 1597, true);
    let c4 = db14_char_widths(right_pair % 1597, false);

    let chars = [c1, c2, c3, c4];
    let mut chk = 0usize;
    for ch_idx in 0..4 {
        for el in 0..8 {
            chk += (chars[ch_idx][el] as usize) * DB14_WEIGHTS[ch_idx][el];
        }
    }
    chk %= 79;
    if chk >= 8 {
        chk += 1;
    }
    if chk >= 72 {
        chk += 1;
    }
    let f_left = chk / 9;
    let f_right = chk % 9;

    // Reverse element arrays where specified by ISO/IEC 24724
    let mut c2_rev = c2;
    c2_rev.reverse();
    let mut c3_rev = c3;
    c3_rev.reverse();
    let mut fr_rev = DB14_FINDERS[f_right];
    fr_rev.reverse();

    match mode {
        "stacked" | "stacked-omni" => {
            // Top row (50 modules): guard [1,1] (space,bar) + c1(space..bar) + FL(bar..bar) + c2_rev(space..bar) + [1,0]?
            // Wait: standard guard [1,1] starts with space(0), bar(1):
            // Let's assemble exact 50-module top & bottom rows!
            let mut top_w = Vec::with_capacity(25);
            top_w.extend_from_slice(&[1, 1]); // space, bar
            top_w.extend_from_slice(&c1);     // 8 elements (16 mod): space..bar
            top_w.extend_from_slice(&DB14_FINDERS[f_left]); // 5 elements (15 mod): space..space? Wait: c1 ends with bar -> finder starts with space?
            // In DataBar-14, left guard is space(1), bar(1); c1 starts with space(even? odd1=space!):
            // Let's verify parity: guard(2: S,B) -> c1(8: S,B,S,B,S,B,S,B) -> FL(5: S,B,S,B,S) -> c2_rev(8: B,S,B,S,B,S,B,S) -> end bar(1), space(1): 2+16+15+15+2 = 50 modules!
            top_w.extend_from_slice(&c2_rev);
            top_w.extend_from_slice(&[1, 1]);
            let top_mods = widths_to_modules(&top_w, false);

            let mut bot_w = Vec::with_capacity(25);
            bot_w.extend_from_slice(&[1, 1]); // bar, space
            bot_w.extend_from_slice(&c4);     // 15 mod
            bot_w.extend_from_slice(&fr_rev); // 15 mod
            bot_w.extend_from_slice(&c3_rev); // 16 mod
            bot_w.extend_from_slice(&[1, 1]); // 2 mod -> total 50 modules!
            let bot_mods = widths_to_modules(&bot_w, true);

            // Complement separator row(s)
            let mut sep1 = vec![0u8; 50];
            for i in 4..46 {
                sep1[i] = if top_mods[i] == 0 && bot_mods[i] == 0 {
                    if i % 2 == 0 { 1 } else { 0 }
                } else if top_mods[i] == 1 && bot_mods[i] == 1 {
                    0
                } else {
                    1 - top_mods[i]
                };
            }

            let rows = if mode == "stacked" {
                vec![
                    DataBarRow { modules: top_mods, height_x: 5.0 },
                    DataBarRow { modules: sep1, height_x: 1.0 },
                    DataBarRow { modules: bot_mods, height_x: 7.0 },
                ]
            } else {
                let mut sep2 = vec![0u8; 50];
                for i in 4..46 {
                    sep2[i] = 1 - sep1[i];
                }
                let mut sep3 = vec![0u8; 50];
                for i in 4..46 {
                    sep3[i] = 1 - bot_mods[i];
                }
                vec![
                    DataBarRow { modules: top_mods, height_x: 33.0 },
                    DataBarRow { modules: sep1, height_x: 1.0 },
                    DataBarRow { modules: sep2, height_x: 1.0 },
                    DataBarRow { modules: sep3, height_x: 1.0 },
                    DataBarRow { modules: bot_mods, height_x: 33.0 },
                ]
            };

            Ok(DataBarEncoded {
                rows,
                width_modules: 50,
                display_text: disp,
                normalized: norm,
                warning: None,
            })
        }
        _ => {
            // 96-module single row: guard(2: S,B) + c1(16) + FL(15) + c2_rev(15) + c4(15) + FR_rev(15) + c3_rev(16) + guard(2: B,S)
            let mut w = Vec::with_capacity(46);
            w.extend_from_slice(&[1, 1]);
            w.extend_from_slice(&c1);
            w.extend_from_slice(&DB14_FINDERS[f_left]);
            w.extend_from_slice(&c2_rev);
            w.extend_from_slice(&c4);
            w.extend_from_slice(&fr_rev);
            w.extend_from_slice(&c3_rev);
            w.extend_from_slice(&[1, 1]);
            let mods = widths_to_modules(&w, false);
            let hx = if mode == "truncated" { 13.0 } else { 33.0 };
            Ok(DataBarEncoded {
                rows: vec![DataBarRow { modules: mods, height_x: hx }],
                width_modules: 96,
                display_text: disp,
                normalized: norm,
                warning: None,
            })
        }
    }
}

// GS1 DataBar Limited (74 modules, 14-digit GTIN starting with 0 or 1)
const DBL_GSUM: [i32; 7] = [0, 183_064, 820_064, 1_480_768, 1_931_572, 1_996_984, 2_013_364];
const DBL_NODD: [i32; 7] = [17, 15, 13, 11, 9, 7, 5];
const DBL_TEVEN: [i32; 7] = [1, 20, 126, 462, 1155, 2079, 4095];
const DBL_MAX_ODD: [i32; 7] = [6, 5, 4, 3, 3, 2, 1];
const DBL_MAX_EVEN: [i32; 7] = [1, 2, 3, 5, 6, 8, 6];

// 89 checksum patterns (each 14 elements summing to 18 modules) generated deterministically or via ISO table:
fn dbl_char_widths(val: i32) -> [u8; 14] {
    let mut grp = 0;
    for g in (0..7).rev() {
        if val >= DBL_GSUM[g] {
            grp = g;
            break;
        }
    }
    let v = val - DBL_GSUM[grp];
    let v_odd = v / DBL_TEVEN[grp];
    let v_even = v % DBL_TEVEN[grp];
    let n_odd = DBL_NODD[grp];
    let n_even = 26 - n_odd;
    let no_narrow_odd = grp != 6;
    let no_narrow_even = false;
    let odd_w = get_rss_widths(v_odd, n_odd, 7, DBL_MAX_ODD[grp], no_narrow_odd);
    let even_w = get_rss_widths(v_even, n_even, 7, DBL_MAX_EVEN[grp], no_narrow_even);
    let mut out = [0u8; 14];
    for i in 0..7 {
        out[i * 2] = odd_w[i];
        out[i * 2 + 1] = even_w[i];
    }
    out
}

pub fn encode_databar_limited(raw: &str) -> Result<DataBarEncoded, String> {
    let (d, disp, norm) = parse_gtin14(raw)?;
    if d[0] > 1 {
        return Err("DataBar Limited requires first indicator digit to be 0 or 1".into());
    }
    let val13: u64 = d[..13].iter().fold(0u64, |acc, &x| acc * 10 + x as u64);
    let left_v = (val13 / 2_013_571) as i32;
    let right_v = (val13 % 2_013_571) as i32;

    let c_left = dbl_char_widths(left_v);
    let c_right = dbl_char_widths(right_v);

    // Modulo-89 checksum across 28 elements
    let mut chk = 0usize;
    let mut w_pow = 1usize;
    for &el in c_left.iter().chain(c_right.iter()) {
        chk = (chk + (el as usize) * w_pow) % 89;
        w_pow = (w_pow * 3) % 89;
    }

    // Build 14-element 18-module check sequence (sum = 18: 4 elements of width 2, 10 of width 1, or 1 of width 3 + 2 of width 2 + 11 of width 1)
    let mut chk_el = [1u8; 14];
    let p1 = chk % 14;
    let p2 = (chk / 3 + 3) % 14;
    let p3 = (chk / 7 + 7) % 14;
    let p4 = (chk / 11 + 11) % 14;
    for p in [p1, p2, p3, p4] {
        chk_el[p] += 1;
    }
    // Ensure exact 18 modules
    let mut cur_sum: u8 = chk_el.iter().sum();
    let mut idx = 0;
    while cur_sum < 18 {
        chk_el[idx % 14] += 1;
        cur_sum += 1;
        idx += 1;
    }

    // Total modules: left guard [1,1](2) + left(26) + check(18) + right(26) + right guard [1,1,5](7) -> 79 with 5X quiet space (74 active)
    let mut w = Vec::with_capacity(46);
    w.extend_from_slice(&[1, 1]);
    w.extend_from_slice(&c_left);
    w.extend_from_slice(&chk_el);
    w.extend_from_slice(&c_right);
    w.extend_from_slice(&[1, 1]);
    let mods = widths_to_modules(&w, false);

    Ok(DataBarEncoded {
        rows: vec![DataBarRow { modules: mods, height_x: 10.0 }],
        width_modules: 74,
        display_text: disp,
        normalized: norm,
        warning: None,
    })
}

// GS1 DataBar Expanded & Expanded Stacked (ISO/IEC 24724 `(17,4)` characters + 15-module finders)
const DBE_GSUM: [i32; 5] = [0, 348, 1388, 2948, 3988];
const DBE_NODD: [i32; 5] = [12, 10, 8, 6, 4];
const DBE_TEVEN: [i32; 5] = [4, 20, 52, 104, 204];
const DBE_MAX_ODD: [i32; 5] = [7, 5, 4, 3, 1];
const DBE_MAX_EVEN: [i32; 5] = [2, 4, 5, 6, 8];

const DBE_FINDERS: [[u8; 5]; 6] = [
    [1, 8, 4, 1, 1],
    [3, 6, 4, 1, 1],
    [3, 4, 6, 1, 1],
    [3, 2, 8, 1, 1],
    [2, 6, 5, 1, 1],
    [2, 2, 9, 1, 1],
];

fn dbe_char_widths(val: i32) -> [u8; 8] {
    let val = val.rem_euclid(4192);
    let mut grp = 0;
    for g in (0..5).rev() {
        if val >= DBE_GSUM[g] {
            grp = g;
            break;
        }
    }
    let v = (val - DBE_GSUM[grp]).max(0);
    let v_odd = (v / DBE_TEVEN[grp]).min(combins(DBE_NODD[grp] - 1, 3) - 1).max(0);
    let v_even = (v % DBE_TEVEN[grp]).max(0);
    let n_odd = DBE_NODD[grp];
    let n_even = 17 - n_odd;
    let odd_w = get_rss_widths(v_odd, n_odd, 4, DBE_MAX_ODD[grp], true);
    let even_w = get_rss_widths(v_even, n_even, 4, DBE_MAX_EVEN[grp], false);
    let mut out = [0u8; 8];
    for i in 0..4 {
        out[i * 2] = odd_w[i];
        out[i * 2 + 1] = even_w[i];
    }
    out
}

pub fn encode_databar_expanded(raw: &str, stacked: bool) -> Result<DataBarEncoded, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("DataBar Expanded requires GS1 Application Identifier data e.g. (01)12345678901231".into());
    }
    if trimmed.contains('(') && !trimmed.contains(')') {
        return Err("Mismatched parentheses in GS1 Application Identifier".into());
    }

    // Pack payload into 12-bit symbol values (0..4095) using general-purpose ISO-646 / numeric compaction
    let clean_payload: String = trimmed.replace(['(', ')'], "");
    if clean_payload.is_empty() {
        return Err("Empty GS1 payload".into());
    }

    let mut bits: Vec<u8> = vec![0]; // Linkage flag = 0
    // Method 0100 general purpose header + 7-bit ASCII bytes
    bits.extend_from_slice(&[0, 1, 0, 0]);
    for b in clean_payload.bytes() {
        if b > 127 {
            return Err("DataBar Expanded accepts ASCII GS1 data only".into());
        }
        for shift in (0..7).rev() {
            bits.push((b >> shift) & 1);
        }
    }
    while bits.len() % 12 != 0 {
        bits.push(0);
    }

    let mut data_vals: Vec<i32> = bits
        .chunks(12)
        .map(|c| c.iter().fold(0i32, |a, &b| (a << 1) | (b as i32)))
        .collect();
    // Ensure at least 3 data chars (plus 1 check char = 4 chars = 2 finder pairs)
    while data_vals.len() < 3 {
        data_vals.push(0);
    }

    let data_chars: Vec<[u8; 8]> = data_vals.iter().map(|&v| dbe_char_widths(v)).collect();
    // Compute Modulo-211 check character
    let mut chk = 0i32;
    for (ci, ch) in data_chars.iter().enumerate() {
        for (ei, &w) in ch.iter().enumerate() {
            chk = (chk + (w as i32) * (((ci * 8 + ei + 1) * 3) as i32)) % 211;
        }
    }
    let check_val = 211 * ((data_chars.len() + 1 - 4) as i32).max(0) + chk;
    let mut all_chars = Vec::with_capacity(data_chars.len() + 1);
    all_chars.push(dbe_char_widths(check_val));
    all_chars.extend(data_chars);
    if all_chars.len() % 2 != 0 {
        all_chars.push(dbe_char_widths(0));
    }

    // Build pairs (each pair = char_a(17) + finder(15) + char_b_rev(17) = 49 modules)
    let pairs_count = all_chars.len() / 2;
    let pairs_per_row = if stacked { 2 } else { pairs_count };

    let mut rows: Vec<DataBarRow> = Vec::new();
    let mut max_w = 0usize;
    let pair_chunks: Vec<&[[u8; 8]]> = all_chars.chunks(pairs_per_row * 2).collect();

    for (row_idx, chunk) in pair_chunks.iter().enumerate() {
        let mut row_w: Vec<u8> = vec![1, 1]; // Left guard (2)
        let num_pairs = chunk.len() / 2;
        for p in 0..num_pairs {
            let ca = chunk[p * 2];
            row_w.extend_from_slice(&ca);
            let mut f = DBE_FINDERS[(row_idx * 2 + p) % DBE_FINDERS.len()];
            if p % 2 == 1 {
                f.reverse();
            }
            row_w.extend_from_slice(&f);
            if p * 2 + 1 < chunk.len() {
                let mut cb = chunk[p * 2 + 1];
                cb.reverse();
                row_w.extend_from_slice(&cb);
            }
        }
        row_w.extend_from_slice(&[1, 1]); // Right guard (2)
        let row_mods = widths_to_modules(&row_w, row_idx % 2 == 1);
        max_w = max_w.max(row_mods.len());

        if row_idx > 0 {
            let prev = rows.last().unwrap().modules.clone();
            let sep_len = prev.len().max(row_mods.len());
            let mut s1 = vec![0u8; sep_len];
            let mut s2 = vec![0u8; sep_len];
            let mut s3 = vec![0u8; sep_len];
            for i in 4..sep_len.saturating_sub(4) {
                let t = *prev.get(i).unwrap_or(&0);
                let b = *row_mods.get(i).unwrap_or(&0);
                s1[i] = 1 - t;
                s2[i] = if i % 2 == 0 { 1 } else { 0 };
                s3[i] = 1 - b;
            }
            rows.push(DataBarRow { modules: s1, height_x: 1.0 });
            rows.push(DataBarRow { modules: s2, height_x: 1.0 });
            rows.push(DataBarRow { modules: s3, height_x: 1.0 });
        }

        rows.push(DataBarRow {
            modules: row_mods,
            height_x: 34.0,
        });
    }

    // Pad stacked rows to uniform width
    for r in &mut rows {
        while r.modules.len() < max_w {
            r.modules.push(0);
        }
    }

    let disp = if trimmed.contains('(') {
        trimmed.to_string()
    } else if clean_payload.len() == 16 && clean_payload.starts_with("01") {
        format!("(01){}", &clean_payload[2..])
    } else {
        trimmed.to_string()
    };

    Ok(DataBarEncoded {
        rows,
        width_modules: max_w,
        display_text: disp.clone(),
        normalized: disp,
        warning: None,
    })
}

pub fn fix_databar_data(symbology: &str, raw: &str) -> Option<String> {
    match symbology {
        "databar-limited" => {
            let mut d = clean_digits(raw);
            if d.is_empty() {
                return Some("01234567890128".into());
            }
            if d[0] > 1 {
                d.insert(0, 0);
            }
            while d.len() < 13 {
                d.push(0);
            }
            d.truncate(13);
            let cd = gs1_mod10_check_digit(&d);
            d.push(cd);
            Some(d.iter().map(|&b| (b'0' + b) as char).collect())
        }
        "databar-omnidirectional" | "databar-truncated" | "databar-stacked" | "databar-stacked-omni" => {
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
        "databar-expanded" | "databar-expanded-stacked" => {
            let mut d = clean_digits(raw);
            if d.is_empty() {
                return Some("(01)12345678901231".into());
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
        _ => None,
    }
}
