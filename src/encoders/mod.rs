pub mod databar;
pub mod industrial;
pub mod postal;
pub mod retail;
pub mod twod;

use crate::models::{BarcodeConfig, BarcodeGeometry, RectMm, TextMm};

const PT_TO_MM: f64 = 0.352_777_778;

pub fn auto_fix_for(cfg: &BarcodeConfig) -> Option<String> {
    let s = cfg.symbology.as_str();
    retail::fix_retail_data(s, &cfg.data)
        .or_else(|| industrial::fix_industrial_data(s, &cfg.data, &cfg.code_set))
        .or_else(|| postal::fix_postal_data(s, &cfg.data))
        .or_else(|| databar::fix_databar_data(s, &cfg.data))
        .or_else(|| twod::fix_twod_data(s, &cfg.data))
}

/// Fixed length for GS1 Application Identifiers (returns `None` for variable-length AIs requiring FNC1/GS).
pub fn gs1_fixed_ai_len(ai: &str) -> Option<usize> {
    match ai {
        "00" => Some(18),
        "01" | "02" | "03" => Some(14),
        "04" => Some(16),
        "11" | "12" | "13" | "14" | "15" | "16" | "17" => Some(6),
        "20" => Some(2),
        "410" | "411" | "412" | "413" | "414" | "415" | "416" | "417" => Some(13),
        _ if ai.len() == 4
            && ai.starts_with('3')
            && matches!(ai.as_bytes()[1], b'1'..=b'6')
            && ai.chars().all(|c| c.is_ascii_digit()) =>
        {
            Some(6)
        }
        _ => None,
    }
}

/// Validates a GS1 Application Identifier and its value (length, numeric/date format, and GTIN/SSCC check digits).
/// Returns `Ok(Some(warning))` for non-fatal advisories or `Err(msg)` for invalid GS1 data.
pub fn validate_gs1_ai(ai: &str, val: &str) -> Result<Option<String>, String> {
    if ai.len() < 2 || ai.len() > 4 || !ai.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("Invalid GS1 Application Identifier '({})'", ai));
    }
    if val.is_empty() {
        return Err(format!("Empty value for GS1 AI ({})", ai));
    }
    if let Some(fixed_len) = gs1_fixed_ai_len(ai) {
        if val.len() != fixed_len {
            return Err(format!(
                "GS1 AI ({}) requires {} characters (got {})",
                ai,
                fixed_len,
                val.len()
            ));
        }
        if !val.chars().all(|c| c.is_ascii_digit()) {
            return Err(format!("GS1 AI ({}) requires numeric digits only", ai));
        }
    }
    // Date format validation (YYMMDD) for GS1 date AIs
    if matches!(ai, "11" | "12" | "13" | "15" | "16" | "17") {
        let mm: u32 = val[2..4].parse().unwrap_or(0);
        let dd: u32 = val[4..6].parse().unwrap_or(99);
        if !(1..=12).contains(&mm) || dd > 31 || (dd == 0 && !matches!(ai, "15" | "17")) {
            return Err(format!(
                "GS1 AI ({}) date '{}' must be valid YYMMDD (MM 01-12, DD 01-31)",
                ai, val
            ));
        }
    }
    // Check digit validation for SSCC-18 (AI 00) and GTIN-14 (AI 01, 02)
    if matches!(ai, "00" | "01" | "02") {
        let d = retail::clean_digits(val);
        let n = d.len();
        let exp = retail::gs1_mod10_check_digit(&d[..n - 1]);
        if d[n - 1] != exp {
            return Err(format!(
                "GS1 AI ({}) check digit mismatch: got {}, expected {}",
                ai,
                d[n - 1],
                exp
            ));
        }
    }
    Ok(None)
}

/// Coalesces adjacent `bar_kind` modules into merged horizontal runs `[start_mod, len_mod]`
fn merge_module_runs(modules: &[u8], target_kind: u8) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut i = 0;
    while i < modules.len() {
        if modules[i] == target_kind {
            let start = i;
            while i < modules.len() && modules[i] == target_kind {
                i += 1;
            }
            runs.push((start, i - start));
        } else {
            i += 1;
        }
    }
    runs
}

fn add_crop_marks(marks: &mut Vec<(f64, f64, f64, f64)>, w: f64, h: f64, show: bool) {
    if !show {
        return;
    }
    let m = 2.2_f64.min(w * 0.12).min(h * 0.18).max(1.0);
    let pad = 0.35;
    // Top-left
    marks.push((pad, pad, pad + m, pad));
    marks.push((pad, pad, pad, pad + m));
    // Top-right
    marks.push((w - pad - m, pad, w - pad, pad));
    marks.push((w - pad, pad, w - pad, pad + m));
    // Bottom-left
    marks.push((pad, h - pad, pad + m, h - pad));
    marks.push((pad, h - pad - m, pad, h - pad));
    // Bottom-right
    marks.push((w - pad - m, h - pad, w - pad, h - pad));
    marks.push((w - pad, h - pad - m, w - pad, h - pad));
}

fn custom_label_text(
    cfg: &BarcodeConfig,
    raw: &str,
    font_override: &str,
    bold: bool,
    align_override: &str,
    q_left: f64,
    total_w: f64,
    q_right: f64,
    y: f64,
    font_size_mm: f64,
    scale: f64,
) -> TextMm {
    let align_src = if !align_override.trim().is_empty() {
        align_override
    } else {
        cfg.label_align.as_str()
    };
    let align = match align_src {
        "left" => "left",
        "right" => "right",
        _ => "center",
    };
    let x = match align {
        "left" => q_left,
        "right" => (total_w - q_right).max(q_left),
        _ => total_w / 2.0,
    };
    let font_family = if !font_override.trim().is_empty() && font_override != "inherit" {
        font_override.to_string()
    } else if !cfg.label_font_family.trim().is_empty() && cfg.label_font_family != "inherit" {
        cfg.label_font_family.clone()
    } else {
        cfg.font_family.clone()
    };
    TextMm {
        text: raw.trim().to_string(),
        x,
        y,
        font_size_mm,
        align: align.into(),
        letter_spacing_mm: 0.02 * scale,
        font_family,
        bold: bold || cfg.label_bold,
    }
}

pub fn build_geometry(cfg: &BarcodeConfig) -> Result<BarcodeGeometry, String> {
    let scale = (cfg.scale_percent / 100.0).clamp(0.15, 10.0);
    let bwa = cfg.bar_width_adjustment_mm.clamp(-0.25, 0.25);
    let sym = cfg.symbology.as_str();
    let top_lbl_mm = (cfg.top_label_size_pt.clamp(4.0, 48.0) * PT_TO_MM) * scale;
    let bot_lbl_mm = (cfg.bottom_label_size_pt.clamp(4.0, 48.0) * PT_TO_MM) * scale;

    // 1. Check if Retail 1D
    if matches!(sym, "ean-13" | "ean-8" | "upc-a" | "upc-e" | "isbn-13" | "ndc") {
        let enc = match sym {
            "ean-13" => retail::encode_ean13(&cfg.data, &cfg.addon, cfg.light_margin_indicator)?,
            "ean-8" => retail::encode_ean8(&cfg.data, cfg.light_margin_indicator)?,
            "upc-a" => retail::encode_upca(&cfg.data, &cfg.addon, cfg.light_margin_indicator)?,
            "upc-e" => retail::encode_upce(&cfg.data, &cfg.addon, cfg.light_margin_indicator)?,
            "isbn-13" => retail::encode_isbn13(&cfg.data, &cfg.addon, cfg.light_margin_indicator)?,
            "ndc" => retail::encode_ndc(&cfg.data, cfg.light_margin_indicator)?,
            _ => unreachable!(),
        };

        let x_mm = 0.33 * scale;
        let base_bar_h = if cfg.auto_bar_height {
            match sym {
                "ean-8" => 18.2 * scale,
                _ => 22.85 * scale,
            }
        } else {
            cfg.bar_height_mm.clamp(2.0, 120.0) * scale
        };
        let guard_ext = if cfg.show_text { 5.0 * x_mm } else { 0.0 };

        let font_mm = if cfg.auto_font_size {
            2.75 * scale
        } else {
            (cfg.font_size_pt.clamp(4.0, 48.0) * PT_TO_MM) * scale
        };
        let _custom_lbl_mm = (cfg.custom_label_size_pt.clamp(4.0, 48.0) * PT_TO_MM) * scale;

        let q_left = if cfg.auto_quiet_zone {
            (enc.left_margin_modules as f64) * x_mm
        } else {
            cfg.quiet_left_mm.max(0.0)
        };
        let q_right = if cfg.auto_quiet_zone {
            (enc.right_margin_modules as f64) * x_mm
        } else {
            cfg.quiet_right_mm.max(0.0)
        };
        let q_top = if cfg.auto_quiet_zone { 1.5 * scale } else { cfg.quiet_top_mm.max(0.0) };
        let q_bot = if cfg.auto_quiet_zone { 1.5 * scale } else { cfg.quiet_bottom_mm.max(0.0) };

        let mut cursor_y = q_top;
        let mut texts = Vec::new();
        let total_w = q_left + (enc.modules.len() as f64) * x_mm + q_right;

        if !cfg.top_label.trim().is_empty() {
            cursor_y += top_lbl_mm;
            texts.push(custom_label_text(cfg, &cfg.top_label, &cfg.top_label_font_family, cfg.top_label_bold, &cfg.top_label_align, q_left, total_w, q_right, cursor_y, top_lbl_mm, scale));
            cursor_y += cfg.top_label_distance_mm.clamp(0.0, 15.0) * scale;
        }

        if cfg.show_text {
            if let Some(ref hdr) = enc.top_header {
                let hdr_sz = font_mm * 0.78;
                cursor_y += hdr_sz;
                texts.push(TextMm {
                    text: hdr.clone(),
                    x: q_left + 47.5 * x_mm,
                    y: cursor_y,
                    font_size_mm: hdr_sz,
                    align: "center".into(),
                    letter_spacing_mm: 0.04 * scale,
                    font_family: cfg.font_family.clone(),
                    bold: false,
                });
                cursor_y += 0.8 * scale;
            }
        }

        let bar_top_y = cursor_y;
        let mut bars = Vec::new();
        let addon_top_offset = if cfg.show_text { font_mm * 0.95 + 0.5 * scale } else { 0.0 };

        // Normal bars (kind 1), Long guard bars (kind 2), Add-on bars (kind 3)
        for &(kind, y0, h) in &[
            (1u8, bar_top_y, base_bar_h),
            (2u8, bar_top_y, base_bar_h + guard_ext),
            (3u8, bar_top_y + addon_top_offset, (base_bar_h + guard_ext - addon_top_offset).max(2.0)),
        ] {
            for (start, len) in merge_module_runs(&enc.modules, kind) {
                let raw_w = (len as f64) * x_mm;
                let adj_w = (raw_w + bwa).max(0.04);
                let x = q_left + (start as f64) * x_mm - (adj_w - raw_w) / 2.0;
                bars.push(RectMm { x, y: y0, w: adj_w, h });
            }
        }

        let mut max_bottom = bar_top_y + base_bar_h + guard_ext;
        if cfg.show_text {
            // GS1 / ISO/IEC 15420: clear vertical gap >= 0.5*X below short bars, native font spacing (0.0)
            let text_gap = cfg.text_distance_mm.max(0.5 * x_mm / scale) * scale;
            let text_y = bar_top_y + base_bar_h + text_gap + font_mm * 0.88;
            let retail_spacing = 0.0;
            for slot in &enc.text_slots {
                let sz = font_mm * slot.scale;
                let y = if slot.above {
                    bar_top_y + sz * 0.82
                } else {
                    text_y
                };
                texts.push(TextMm {
                    text: slot.text.clone(),
                    x: q_left + slot.center_module * x_mm,
                    y,
                    font_size_mm: sz,
                    align: "center".into(),
                    letter_spacing_mm: retail_spacing,
                    font_family: cfg.font_family.clone(),
                    bold: false,
                });
                if !slot.above {
                    max_bottom = max_bottom.max(y + sz * 0.25);
                }
            }
        }

        if !cfg.bottom_label.trim().is_empty() {
            max_bottom += cfg.bottom_label_distance_mm.clamp(0.0, 15.0) * scale + bot_lbl_mm;
            texts.push(custom_label_text(cfg, &cfg.bottom_label, &cfg.bottom_label_font_family, cfg.bottom_label_bold, &cfg.bottom_label_align, q_left, total_w, q_right, max_bottom, bot_lbl_mm, scale));
            max_bottom += bot_lbl_mm * 0.25;
        }

        let total_h = max_bottom + q_bot;
        let mut crop_marks = Vec::new();
        add_crop_marks(&mut crop_marks, total_w, total_h, cfg.show_crop_marks);

        return Ok(BarcodeGeometry {
            width_mm: total_w,
            height_mm: total_h,
            bars,
            frames: Vec::new(),
            texts,
            crop_marks,
            normalized_data: enc.normalized,
            warning: enc.warning,
            logo_box: None,
            density_info: None,
        });
    }

    // 2. Check if Postal 4-state / height-modulated
    if matches!(
        sym,
        "rm4scc" | "kix" | "australian-post" | "japan-post" | "usps-postnet" | "usps-planet" | "usps-onecode"
    ) {
        let enc = match sym {
            "rm4scc" => postal::encode_rm4scc(&cfg.data)?,
            "kix" => postal::encode_kix(&cfg.data)?,
            "australian-post" => postal::encode_australian_post(&cfg.data)?,
            "japan-post" => postal::encode_japan_post(&cfg.data)?,
            "usps-postnet" => postal::encode_postnet(&cfg.data)?,
            "usps-planet" => postal::encode_planet(&cfg.data)?,
            "usps-onecode" => postal::encode_usps_onecode(&cfg.data)?,
            _ => unreachable!(),
        };

        let bw = (enc.bar_width_mm * scale + bwa).max(0.06);
        let pitch = enc.pitch_mm * scale;
        let full_h = if cfg.auto_bar_height {
            enc.nominal_height_mm * scale
        } else {
            cfg.bar_height_mm.clamp(2.0, 60.0) * scale
        };

        let q_left = if cfg.auto_quiet_zone { 2.5 * scale } else { cfg.quiet_left_mm.max(0.0) };
        let q_right = if cfg.auto_quiet_zone { 2.5 * scale } else { cfg.quiet_right_mm.max(0.0) };
        let q_top = if cfg.auto_quiet_zone { 2.0 * scale } else { cfg.quiet_top_mm.max(0.0) };
        let q_bot = if cfg.auto_quiet_zone { 2.0 * scale } else { cfg.quiet_bottom_mm.max(0.0) };

        let content_w = if enc.bars.is_empty() {
            0.0
        } else {
            ((enc.bars.len() - 1) as f64) * pitch + bw
        };
        let total_w = q_left + content_w + q_right;
        let font_mm = if cfg.auto_font_size {
            2.3 * scale
        } else {
            (cfg.font_size_pt.clamp(4.0, 36.0) * PT_TO_MM) * scale
        };
        let _custom_lbl_mm = (cfg.custom_label_size_pt.clamp(4.0, 36.0) * PT_TO_MM) * scale;

        let mut cursor_y = q_top;
        let mut texts = Vec::new();

        if !cfg.top_label.trim().is_empty() {
            cursor_y += top_lbl_mm;
            texts.push(custom_label_text(cfg, &cfg.top_label, &cfg.top_label_font_family, cfg.top_label_bold, &cfg.top_label_align, q_left, total_w, q_right, cursor_y, top_lbl_mm, scale));
            cursor_y += cfg.top_label_distance_mm.clamp(0.0, 15.0) * scale;
        }

        // Note: Postal 4-state barcodes normally hide HRI text unless explicitly toggled above/under;
        // in Screenshots 1, 3, 4, 5 postal barcodes show clean 4-state bars without HRI by default unless custom label or requested
        let show_postal_hri = cfg.show_text && !cfg.auto_font_size;
        if show_postal_hri && !cfg.text_under_barcode {
            cursor_y += font_mm;
            texts.push(TextMm {
                text: enc.normalized.clone(),
                x: total_w / 2.0,
                y: cursor_y,
                font_size_mm: font_mm,
                align: "center".into(),
                letter_spacing_mm: 0.0,
                font_family: cfg.font_family.clone(),
                bold: false,
            });
            cursor_y += cfg.text_distance_mm.max(0.4) * scale;
        }

        let bar_y0 = cursor_y;
        let mut bars = Vec::with_capacity(enc.bars.len());
        for (i, &b) in enc.bars.iter().enumerate() {
            let (yn0, yn1) = b.y_span();
            let x = q_left + (i as f64) * pitch;
            bars.push(RectMm {
                x,
                y: bar_y0 + yn0 * full_h,
                w: bw,
                h: (yn1 - yn0) * full_h,
            });
        }
        cursor_y += full_h;

        if show_postal_hri && cfg.text_under_barcode {
            cursor_y += cfg.text_distance_mm.max(0.5) * scale + font_mm;
            texts.push(TextMm {
                text: enc.normalized.clone(),
                x: total_w / 2.0,
                y: cursor_y,
                font_size_mm: font_mm,
                align: "center".into(),
                letter_spacing_mm: 0.0,
                font_family: cfg.font_family.clone(),
                bold: false,
            });
            cursor_y += font_mm * 0.2;
        }

        if !cfg.bottom_label.trim().is_empty() {
            cursor_y += cfg.bottom_label_distance_mm.clamp(0.0, 15.0) * scale + bot_lbl_mm;
            texts.push(custom_label_text(cfg, &cfg.bottom_label, &cfg.bottom_label_font_family, cfg.bottom_label_bold, &cfg.bottom_label_align, q_left, total_w, q_right, cursor_y, bot_lbl_mm, scale));
            cursor_y += bot_lbl_mm * 0.25;
        }

        let total_h = cursor_y + q_bot;
        let mut crop_marks = Vec::new();
        add_crop_marks(&mut crop_marks, total_w, total_h, cfg.show_crop_marks);

        return Ok(BarcodeGeometry {
            width_mm: total_w,
            height_mm: total_h,
            bars,
            frames: Vec::new(),
            texts,
            crop_marks,
            normalized_data: enc.normalized,
            warning: enc.warning,
            logo_box: None,
            density_info: None,
        });
    }

    // 3. Check if GS1 DataBar family
    if sym.starts_with("databar-") {
        let enc = match sym {
            "databar-omnidirectional" => databar::encode_databar_14(&cfg.data, "omni")?,
            "databar-truncated" => databar::encode_databar_14(&cfg.data, "truncated")?,
            "databar-stacked" => databar::encode_databar_14(&cfg.data, "stacked")?,
            "databar-stacked-omni" => databar::encode_databar_14(&cfg.data, "stacked-omni")?,
            "databar-limited" => databar::encode_databar_limited(&cfg.data)?,
            "databar-expanded" => databar::encode_databar_expanded(&cfg.data, false)?,
            "databar-expanded-stacked" => databar::encode_databar_expanded(&cfg.data, true)?,
            _ => return Err("Unknown DataBar variant".into()),
        };

        let x_mm = 0.28 * scale;
        let q_left = if cfg.auto_quiet_zone { 2.5 * scale } else { cfg.quiet_left_mm.max(0.0) };
        let q_right = if cfg.auto_quiet_zone { 2.5 * scale } else { cfg.quiet_right_mm.max(0.0) };
        let q_top = if cfg.auto_quiet_zone { 1.5 * scale } else { cfg.quiet_top_mm.max(0.0) };
        let q_bot = if cfg.auto_quiet_zone { 1.5 * scale } else { cfg.quiet_bottom_mm.max(0.0) };

        let content_w = (enc.width_modules as f64) * x_mm;
        let total_w = q_left + content_w + q_right;
        let font_mm = if cfg.auto_font_size {
            2.35 * scale
        } else {
            (cfg.font_size_pt.clamp(4.0, 36.0) * PT_TO_MM) * scale
        };
        let _custom_lbl_mm = (cfg.custom_label_size_pt.clamp(4.0, 36.0) * PT_TO_MM) * scale;

        let mut cursor_y = q_top;
        let mut texts = Vec::new();
        let mut bars = Vec::new();

        if !cfg.top_label.trim().is_empty() {
            cursor_y += top_lbl_mm;
            texts.push(custom_label_text(cfg, &cfg.top_label, &cfg.top_label_font_family, cfg.top_label_bold, &cfg.top_label_align, q_left, total_w, q_right, cursor_y, top_lbl_mm, scale));
            cursor_y += cfg.top_label_distance_mm.clamp(0.0, 15.0) * scale;
        }

        if cfg.show_text && !cfg.text_under_barcode {
            cursor_y += font_mm;
            texts.push(TextMm {
                text: enc.display_text.clone(),
                x: total_w / 2.0,
                y: cursor_y,
                font_size_mm: font_mm,
                align: "center".into(),
                letter_spacing_mm: 0.0,
                font_family: cfg.font_family.clone(),
                bold: false,
            });
            cursor_y += cfg.text_distance_mm.max(0.3) * scale;
        }

        let total_hx: f64 = enc.rows.iter().map(|r| r.height_x).sum();
        let height_scale = if cfg.auto_bar_height {
            1.0
        } else {
            (cfg.bar_height_mm.clamp(2.0, 100.0) * scale) / (total_hx * x_mm).max(0.1)
        };

        for row in &enc.rows {
            let rh = row.height_x * x_mm * height_scale;
            for (start, len) in merge_module_runs(&row.modules, 1) {
                let raw_w = (len as f64) * x_mm;
                let adj_w = (raw_w + bwa).max(0.04);
                let x = q_left + (start as f64) * x_mm - (adj_w - raw_w) / 2.0;
                bars.push(RectMm {
                    x,
                    y: cursor_y,
                    w: adj_w,
                    h: rh + 0.02, // seamless vertical stitch
                });
            }
            cursor_y += rh;
        }

        if cfg.show_text && cfg.text_under_barcode {
            cursor_y += cfg.text_distance_mm.max(0.3) * scale + font_mm * 0.92;
            texts.push(TextMm {
                text: enc.display_text.clone(),
                x: total_w / 2.0,
                y: cursor_y,
                font_size_mm: font_mm,
                align: "center".into(),
                letter_spacing_mm: 0.0,
                font_family: cfg.font_family.clone(),
                bold: false,
            });
            cursor_y += font_mm * 0.25;
        }

        if !cfg.bottom_label.trim().is_empty() {
            cursor_y += cfg.bottom_label_distance_mm.clamp(0.0, 15.0) * scale + bot_lbl_mm;
            texts.push(custom_label_text(cfg, &cfg.bottom_label, &cfg.bottom_label_font_family, cfg.bottom_label_bold, &cfg.bottom_label_align, q_left, total_w, q_right, cursor_y, bot_lbl_mm, scale));
            cursor_y += bot_lbl_mm * 0.25;
        }

        let total_h = cursor_y + q_bot;
        let mut crop_marks = Vec::new();
        add_crop_marks(&mut crop_marks, total_w, total_h, cfg.show_crop_marks);

        return Ok(BarcodeGeometry {
            width_mm: total_w,
            height_mm: total_h,
            bars,
            frames: Vec::new(),
            texts,
            crop_marks,
            normalized_data: enc.normalized,
            warning: enc.warning,
            logo_box: None,
            density_info: None,
        });
    }

    // 4. Check if 2D Matrix / Stacked (QR, Micro QR, Wi-Fi QR, vCard QR, EPC QR, DataMatrix, GS1 DataMatrix, Aztec, PDF-417)
    if matches!(
        sym,
        "qr-code"
            | "micro-qr"
            | "wifi-qr"
            | "qr-vcard"
            | "epc-qr"
            | "datamatrix"
            | "gs1-datamatrix"
            | "aztec"
            | "pdf-417"
    ) {
        let mat = match sym {
            "qr-code" | "wifi-qr" | "qr-vcard" | "epc-qr" => twod::encode_qr_variant(cfg)?,
            "micro-qr" => twod::encode_micro_qr(&cfg.data, &cfg.ec_level)?,
            "datamatrix" => twod::encode_datamatrix_variant(&cfg.data, false)?,
            "gs1-datamatrix" => twod::encode_datamatrix_variant(&cfg.data, true)?,
            "aztec" => twod::encode_aztec(&cfg.data, &cfg.ec_level)?,
            "pdf-417" => twod::encode_pdf417(&cfg.data, &cfg.ec_level)?,
            _ => unreachable!(),
        };

        let mod_w = mat.default_module_mm * scale;
        let mod_h = if !cfg.auto_bar_height && sym == "pdf-417" {
            (cfg.bar_height_mm.clamp(3.0, 120.0) * scale) / (mat.height as f64).max(1.0)
        } else {
            mod_w * mat.module_aspect_y
        };

        let q_def = (mat.quiet_modules as f64) * mod_w;
        let q_left = if cfg.auto_quiet_zone { q_def } else { cfg.quiet_left_mm.max(0.0) };
        let q_right = if cfg.auto_quiet_zone { q_def } else { cfg.quiet_right_mm.max(0.0) };
        let q_top = if cfg.auto_quiet_zone { q_def } else { cfg.quiet_top_mm.max(0.0) };
        let q_bot = if cfg.auto_quiet_zone { q_def } else { cfg.quiet_bottom_mm.max(0.0) };

        let content_w = (mat.width as f64) * mod_w;
        let content_h = (mat.height as f64) * mod_h;
        let total_w = q_left + content_w + q_right;
        let _custom_lbl_mm = (cfg.custom_label_size_pt.clamp(4.0, 36.0) * PT_TO_MM) * scale;

        let mut cursor_y = q_top;
        let mut texts = Vec::new();
        if !cfg.top_label.trim().is_empty() {
            cursor_y += top_lbl_mm;
            texts.push(custom_label_text(cfg, &cfg.top_label, &cfg.top_label_font_family, cfg.top_label_bold, &cfg.top_label_align, q_left, total_w, q_right, cursor_y, top_lbl_mm, scale));
            cursor_y += cfg.top_label_distance_mm.clamp(0.0, 15.0) * scale;
        }

        let matrix_top_y = cursor_y;
        let logo_box = mat.logo_box_modules.map(|(start, cut)| RectMm {
            x: q_left + (start as f64) * mod_w,
            y: matrix_top_y + (start as f64) * mod_h,
            w: (cut as f64) * mod_w,
            h: (cut as f64) * mod_h,
        });

        let mut bars = Vec::new();
        for r in 0..mat.height {
            let mut c = 0;
            while c < mat.width {
                if mat.cells[r * mat.width + c] {
                    let start = c;
                    while c < mat.width && mat.cells[r * mat.width + c] {
                        c += 1;
                    }
                    let run = c - start;
                    let raw_w = (run as f64) * mod_w;
                    let adj_w = (raw_w + bwa).max(0.04);
                    let adj_h = (mod_h + bwa).max(0.04);
                    bars.push(RectMm {
                        x: q_left + (start as f64) * mod_w - (adj_w - raw_w) / 2.0,
                        y: cursor_y + (r as f64) * mod_h - (adj_h - mod_h) / 2.0,
                        w: adj_w,
                        h: adj_h + 0.012, // eliminate subpixel hairline gaps between rows
                    });
                } else {
                    c += 1;
                }
            }
        }
        cursor_y += content_h;

        if !cfg.bottom_label.trim().is_empty() {
            cursor_y += cfg.bottom_label_distance_mm.clamp(0.0, 15.0) * scale + bot_lbl_mm;
            texts.push(custom_label_text(cfg, &cfg.bottom_label, &cfg.bottom_label_font_family, cfg.bottom_label_bold, &cfg.bottom_label_align, q_left, total_w, q_right, cursor_y, bot_lbl_mm, scale));
            cursor_y += bot_lbl_mm * 0.25;
        }

        let total_h = cursor_y + q_bot;
        let mut crop_marks = Vec::new();
        add_crop_marks(&mut crop_marks, total_w, total_h, cfg.show_crop_marks);

        let bytes_len = mat.normalized.as_bytes().len();
        let density_info = Some(match sym {
            "qr-code" | "wifi-qr" | "qr-vcard" | "epc-qr" => {
                let ver = (mat.width.saturating_sub(17)) / 4;
                format!("{}B|V{}({}×{})|{:.2}mm/dot", bytes_len, ver, mat.width, mat.height, mod_w)
            }
            "micro-qr" => {
                let m_ver = (mat.width.saturating_sub(9)) / 2;
                format!("{}B|M{}({}×{})|{:.2}mm/dot", bytes_len, m_ver, mat.width, mat.height, mod_w)
            }
            _ => format!("{}B|{}×{}|{:.2}mm/dot", bytes_len, mat.width, mat.height, mod_w),
        });

        return Ok(BarcodeGeometry {
            width_mm: total_w,
            height_mm: total_h,
            bars,
            frames: Vec::new(),
            texts,
            crop_marks,
            normalized_data: mat.normalized,
            warning: mat.warning,
            logo_box,
            density_info,
        });
    }

    // 5. Industrial Linear 1D (Code-128, GS1-128, Code-39, Code-39 Full ASCII, Code-93, Code-11, Codabar, MSI, ITF, Standard 2 of 5, ITF-14, Pharmacode, Telepen, BC412)
    let enc = match sym {
        "code-128" => industrial::encode_code128(&cfg.data, &cfg.code_set, cfg.light_margin_indicator)?,
        "gs1-128" => industrial::encode_gs1_128(&cfg.data)?,
        "code-39" => industrial::encode_code39(&cfg.data, cfg.include_checksum)?,
        "code-39-ascii" => industrial::encode_code39_full_ascii(&cfg.data, cfg.include_checksum)?,
        "code-93" => industrial::encode_code93(&cfg.data)?,
        "code-11" => industrial::encode_code11(&cfg.data, cfg.include_checksum)?,
        "codabar" => industrial::encode_codabar(&cfg.data)?,
        "msi" => industrial::encode_msi(&cfg.data, cfg.include_checksum)?,
        "interleaved-2of5" => industrial::encode_itf(&cfg.data, cfg.include_checksum)?,
        "standard-2of5" => industrial::encode_standard_2of5(&cfg.data, cfg.include_checksum)?,
        "itf-14" => industrial::encode_itf14(&cfg.data, cfg.bearer_bars)?,
        "pharmacode" => industrial::encode_pharmacode(&cfg.data)?,
        "telepen" => industrial::encode_telepen(&cfg.data)?,
        "bc412" => industrial::encode_bc412(&cfg.data, cfg.include_checksum)?,
        _ => return Err(format!("Unsupported symbology '{}'", sym)),
    };

    let x_mm = match sym {
        "pharmacode" => 0.50 * scale,
        "itf-14" => 0.495 * scale,
        _ => 0.254 * scale, // Crisp 300-DPI-aligned 10 mil (0.254 mm -> ~38.04 mm for Code-128 "0696-S509989" just like Screenshot 6!)
    };
    let bar_h = if cfg.auto_bar_height {
        match sym {
            "itf-14" => 14.0 * scale,
            _ => 8.0 * scale, // Matches Screenshot 7 "Bar height 8.00 mm"!
        }
    } else {
        cfg.bar_height_mm.clamp(2.0, 120.0) * scale
    };

    let font_mm = if cfg.auto_font_size {
        (7.0 * PT_TO_MM) * scale // Matches Screenshot 7 "Font size 7.0 pt"!
    } else {
        (cfg.font_size_pt.clamp(4.0, 48.0) * PT_TO_MM) * scale
    };
    let _custom_lbl_mm = (cfg.custom_label_size_pt.clamp(4.0, 48.0) * PT_TO_MM) * scale;

    let q_def = (enc.quiet_zone_modules as f64) * x_mm;
    let q_left = if cfg.auto_quiet_zone { q_def } else { cfg.quiet_left_mm.max(0.0) };
    let q_right = if cfg.auto_quiet_zone { q_def } else { cfg.quiet_right_mm.max(0.0) };
    let q_top = if cfg.auto_quiet_zone { 1.8 * scale } else { cfg.quiet_top_mm.max(0.0) };
    let q_bot = if cfg.auto_quiet_zone { 1.8 * scale } else { cfg.quiet_bottom_mm.max(0.0) };

    let bearer_t = if enc.has_bearer_frame { 1.45 * scale } else { 0.0 };
    let content_w = (enc.modules.len() as f64) * x_mm;
    let total_w = q_left + content_w + q_right + bearer_t * 2.0;

    let mut cursor_y = q_top;
    let mut texts = Vec::new();
    let mut bars = Vec::new();
    let mut frames = Vec::new();

    if !cfg.top_label.trim().is_empty() {
        cursor_y += top_lbl_mm;
        texts.push(custom_label_text(cfg, &cfg.top_label, &cfg.top_label_font_family, cfg.top_label_bold, &cfg.top_label_align, q_left, total_w, q_right, cursor_y, top_lbl_mm, scale));
        cursor_y += cfg.top_label_distance_mm.clamp(0.0, 15.0) * scale;
    }

    if cfg.show_text && !cfg.text_under_barcode {
        cursor_y += font_mm;
        texts.push(TextMm {
            text: enc.display_text.clone(),
            x: total_w / 2.0,
            y: cursor_y,
            font_size_mm: font_mm,
            align: "center".into(),
            letter_spacing_mm: 0.0,
            font_family: cfg.font_family.clone(),
            bold: false,
        });
        cursor_y += cfg.text_distance_mm.max(0.2) * scale;
    }

    let bar_x0 = q_left + bearer_t;
    let bar_y0 = cursor_y + bearer_t;

    if enc.has_bearer_frame {
        // Horizontal top and bottom thick bearer bars (like Screenshot 3 ITF-14) + optional full frame
        bars.push(RectMm {
            x: bearer_t * 0.5,
            y: cursor_y,
            w: total_w - bearer_t,
            h: bearer_t,
        });
        bars.push(RectMm {
            x: bearer_t * 0.5,
            y: bar_y0 + bar_h,
            w: total_w - bearer_t,
            h: bearer_t,
        });
        let _ = &mut frames;
    }

    for (start, len) in merge_module_runs(&enc.modules, 1) {
        let raw_w = (len as f64) * x_mm;
        let adj_w = (raw_w + bwa).max(0.03);
        let x = bar_x0 + (start as f64) * x_mm - (adj_w - raw_w) / 2.0;
        bars.push(RectMm {
            x,
            y: bar_y0,
            w: adj_w,
            h: bar_h,
        });
    }

    cursor_y = bar_y0 + bar_h + bearer_t;

    if cfg.show_text && cfg.text_under_barcode {
        cursor_y += cfg.text_distance_mm.max(0.2) * scale + font_mm * 0.90;
        texts.push(TextMm {
            text: enc.display_text.clone(),
            x: total_w / 2.0,
            y: cursor_y,
            font_size_mm: font_mm,
            align: "center".into(),
            letter_spacing_mm: 0.0,
            font_family: cfg.font_family.clone(),
            bold: false,
        });
        cursor_y += font_mm * 0.25;
    }

    if !cfg.bottom_label.trim().is_empty() {
        cursor_y += cfg.bottom_label_distance_mm.clamp(0.0, 15.0) * scale + bot_lbl_mm;
        texts.push(custom_label_text(cfg, &cfg.bottom_label, &cfg.bottom_label_font_family, cfg.bottom_label_bold, &cfg.bottom_label_align, q_left, total_w, q_right, cursor_y, bot_lbl_mm, scale));
        cursor_y += bot_lbl_mm * 0.25;
    }

    let total_h = cursor_y + q_bot;
    let mut crop_marks = Vec::new();
    add_crop_marks(&mut crop_marks, total_w, total_h, cfg.show_crop_marks);

    Ok(BarcodeGeometry {
        width_mm: total_w,
        height_mm: total_h,
        bars,
        frames,
        texts,
        crop_marks,
        normalized_data: enc.normalized,
        warning: enc.warning,
        logo_box: None,
        density_info: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{all_symbologies, BarcodeConfig};

    fn cfg_for(sym: &str, data: &str) -> BarcodeConfig {
        let mut cfg = BarcodeConfig::default();
        cfg.symbology = sym.into();
        cfg.data = data.into();
        cfg
    }

    #[test]
    fn all_registered_symbologies_encode_default_data() {
        for meta in all_symbologies() {
            let mut cfg = BarcodeConfig::default();
            cfg.symbology = meta.id.clone();
            cfg.data = meta.default_data.clone();
            cfg.addon = meta.default_addon.clone();
            let res = build_geometry(&cfg);
            assert!(
                res.is_ok(),
                "Default data for '{}' failed: {:?}",
                meta.id,
                res.err()
            );
            let geom = res.unwrap();
            assert!(geom.width_mm > 0.0 && geom.height_mm > 0.0);
            assert!(!geom.bars.is_empty());
        }
    }

    #[test]
    fn retail_check_digits_and_warnings() {
        // 12-digit EAN-13 calculates check digit and emits notice
        let ean12 = build_geometry(&cfg_for("ean-13", "885720070755")).unwrap();
        assert_eq!(ean12.normalized_data, "8857200707558");
        assert!(ean12.warning.is_some());

        // Invalid check digit rejected
        assert!(build_geometry(&cfg_for("ean-13", "8857200707559")).is_err());

        // Invalid UPC-E 6-digit form (last digit 3 with 3rd digit <= 2) rejected
        assert!(build_geometry(&cfg_for("upc-e", "121453")).is_err());
        assert!(build_geometry(&cfg_for("upc-e", "123453")).is_ok());
    }

    #[test]
    fn new_1d_and_postal_symbologies() {
        assert!(build_geometry(&cfg_for("code-11", "12345-6789")).is_ok());
        assert!(build_geometry(&cfg_for("code-11", "123A")).is_err());

        assert!(build_geometry(&cfg_for("msi", "12345678")).is_ok());
        assert!(build_geometry(&cfg_for("msi", "12AB")).is_err());

        assert!(build_geometry(&cfg_for("standard-2of5", "12345678")).is_ok());
        assert!(build_geometry(&cfg_for("standard-2of5", "")).is_err());

        assert!(build_geometry(&cfg_for("telepen", "Telepen_123!")).is_ok());
        assert!(build_geometry(&cfg_for("telepen", "สวัสดี")).is_err());

        assert!(build_geometry(&cfg_for("code-39-ascii", "Hello-World! 123")).is_ok());
        assert!(build_geometry(&cfg_for("code-39", "Hello")).is_ok()); // standard Code 39 uppercases

        assert!(build_geometry(&cfg_for("japan-post", "1000001-1-1-1")).is_ok());
        assert!(build_geometry(&cfg_for("japan-post", "123456789012345678901")).is_err());
    }

    #[test]
    fn micro_qr_versions_and_capacity() {
        // M1 Numeric
        let m1 = twod::encode_micro_qr("12345", "L").unwrap();
        assert_eq!(m1.width, 11);
        assert_eq!(m1.quiet_modules, 2);

        // M2/M3 Alphanumeric
        let m3 = twod::encode_micro_qr("ABC-123", "M").unwrap();
        assert!(m3.width == 13 || m3.width == 15);

        // M3 Byte
        let m3_byte = twod::encode_micro_qr("hello!", "L").unwrap();
        assert_eq!(m3_byte.width, 15);

        // M4 Byte
        let m4 = twod::encode_micro_qr("hello_world!", "L").unwrap();
        assert_eq!(m4.width, 17);

        // Overflow rejected cleanly
        assert!(twod::encode_micro_qr("This string is way too long for Micro QR", "L").is_err());
    }

    #[test]
    fn gs1_validation_and_unicode_qr() {
        // Valid GS1-128 and GS1 DataMatrix
        assert!(build_geometry(&cfg_for("gs1-128", "(01)08857200707558(17)271231(10)LOT01")).is_ok());
        assert!(build_geometry(&cfg_for("gs1-datamatrix", "(01)08857200707558(17)271231(10)LOT01")).is_ok());

        // Bad GTIN-14 check digit
        assert!(build_geometry(&cfg_for("gs1-128", "(01)08857200707559")).is_err());
        // Bad date (month 13)
        assert!(build_geometry(&cfg_for("gs1-datamatrix", "(01)08857200707558(17)271331")).is_err());

        // Thai & Emoji UTF-8 in QR Code
        assert!(build_geometry(&cfg_for("qr-code", "ทดสอบภาษาไทย 🚀")).is_ok());
    }
}
