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

pub fn build_geometry(cfg: &BarcodeConfig) -> Result<BarcodeGeometry, String> {
    let scale = (cfg.scale_percent / 100.0).clamp(0.15, 10.0);
    let bwa = cfg.bar_width_adjustment_mm.clamp(-0.25, 0.25);
    let sym = cfg.symbology.as_str();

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
        let custom_lbl_mm = (cfg.custom_label_size_pt.clamp(4.0, 48.0) * PT_TO_MM) * scale;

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
            cursor_y += custom_lbl_mm;
            texts.push(TextMm {
                text: cfg.top_label.trim().to_string(),
                x: total_w / 2.0,
                y: cursor_y,
                font_size_mm: custom_lbl_mm,
                align: "center".into(),
                letter_spacing_mm: 0.05 * scale,
                font_family: cfg.font_family.clone(),
            });
            cursor_y += 1.0 * scale;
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
            let text_y = bar_top_y + base_bar_h + cfg.text_distance_mm.max(0.2) * scale + font_mm * 0.82;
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
                    letter_spacing_mm: 0.14 * scale,
                    font_family: cfg.font_family.clone(),
                });
                if !slot.above {
                    max_bottom = max_bottom.max(y + sz * 0.25);
                }
            }
        }

        if !cfg.bottom_label.trim().is_empty() {
            max_bottom += 1.0 * scale + custom_lbl_mm;
            texts.push(TextMm {
                text: cfg.bottom_label.trim().to_string(),
                x: total_w / 2.0,
                y: max_bottom,
                font_size_mm: custom_lbl_mm,
                align: "center".into(),
                letter_spacing_mm: 0.05 * scale,
                font_family: cfg.font_family.clone(),
            });
            max_bottom += custom_lbl_mm * 0.25;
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
        });
    }

    // 2. Check if Postal 4-state / height-modulated
    if matches!(sym, "rm4scc" | "kix" | "australian-post" | "usps-postnet" | "usps-planet" | "usps-onecode") {
        let enc = match sym {
            "rm4scc" => postal::encode_rm4scc(&cfg.data)?,
            "kix" => postal::encode_kix(&cfg.data)?,
            "australian-post" => postal::encode_australian_post(&cfg.data)?,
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
        let custom_lbl_mm = (cfg.custom_label_size_pt.clamp(4.0, 36.0) * PT_TO_MM) * scale;

        let mut cursor_y = q_top;
        let mut texts = Vec::new();

        if !cfg.top_label.trim().is_empty() {
            cursor_y += custom_lbl_mm;
            texts.push(TextMm {
                text: cfg.top_label.trim().to_string(),
                x: total_w / 2.0,
                y: cursor_y,
                font_size_mm: custom_lbl_mm,
                align: "center".into(),
                letter_spacing_mm: 0.05 * scale,
                font_family: cfg.font_family.clone(),
            });
            cursor_y += 1.0 * scale;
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
                letter_spacing_mm: 0.1 * scale,
                font_family: cfg.font_family.clone(),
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
                letter_spacing_mm: 0.1 * scale,
                font_family: cfg.font_family.clone(),
            });
            cursor_y += font_mm * 0.2;
        }

        if !cfg.bottom_label.trim().is_empty() {
            cursor_y += 1.0 * scale + custom_lbl_mm;
            texts.push(TextMm {
                text: cfg.bottom_label.trim().to_string(),
                x: total_w / 2.0,
                y: cursor_y,
                font_size_mm: custom_lbl_mm,
                align: "center".into(),
                letter_spacing_mm: 0.05 * scale,
                font_family: cfg.font_family.clone(),
            });
            cursor_y += custom_lbl_mm * 0.25;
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
        let custom_lbl_mm = (cfg.custom_label_size_pt.clamp(4.0, 36.0) * PT_TO_MM) * scale;

        let mut cursor_y = q_top;
        let mut texts = Vec::new();
        let mut bars = Vec::new();

        if !cfg.top_label.trim().is_empty() {
            cursor_y += custom_lbl_mm;
            texts.push(TextMm {
                text: cfg.top_label.trim().to_string(),
                x: total_w / 2.0,
                y: cursor_y,
                font_size_mm: custom_lbl_mm,
                align: "center".into(),
                letter_spacing_mm: 0.05 * scale,
                font_family: cfg.font_family.clone(),
            });
            cursor_y += 1.0 * scale;
        }

        if cfg.show_text && !cfg.text_under_barcode {
            cursor_y += font_mm;
            texts.push(TextMm {
                text: enc.display_text.clone(),
                x: total_w / 2.0,
                y: cursor_y,
                font_size_mm: font_mm,
                align: "center".into(),
                letter_spacing_mm: 0.1 * scale,
                font_family: cfg.font_family.clone(),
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
                letter_spacing_mm: 0.10 * scale,
                font_family: cfg.font_family.clone(),
            });
            cursor_y += font_mm * 0.25;
        }

        if !cfg.bottom_label.trim().is_empty() {
            cursor_y += 1.0 * scale + custom_lbl_mm;
            texts.push(TextMm {
                text: cfg.bottom_label.trim().to_string(),
                x: total_w / 2.0,
                y: cursor_y,
                font_size_mm: custom_lbl_mm,
                align: "center".into(),
                letter_spacing_mm: 0.05 * scale,
                font_family: cfg.font_family.clone(),
            });
            cursor_y += custom_lbl_mm * 0.25;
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
        });
    }

    // 4. Check if 2D Matrix / Stacked (QR, Wi-Fi QR, vCard QR, EPC QR, DataMatrix, GS1 DataMatrix, Aztec, PDF-417)
    if matches!(
        sym,
        "qr-code" | "wifi-qr" | "qr-vcard" | "epc-qr" | "datamatrix" | "gs1-datamatrix" | "aztec" | "pdf-417"
    ) {
        let mat = match sym {
            "qr-code" | "wifi-qr" | "qr-vcard" | "epc-qr" => twod::encode_qr_variant(cfg)?,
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
        let custom_lbl_mm = (cfg.custom_label_size_pt.clamp(4.0, 36.0) * PT_TO_MM) * scale;

        let mut cursor_y = q_top;
        let mut texts = Vec::new();
        if !cfg.top_label.trim().is_empty() {
            cursor_y += custom_lbl_mm;
            texts.push(TextMm {
                text: cfg.top_label.trim().to_string(),
                x: total_w / 2.0,
                y: cursor_y,
                font_size_mm: custom_lbl_mm,
                align: "center".into(),
                letter_spacing_mm: 0.05 * scale,
                font_family: cfg.font_family.clone(),
            });
            cursor_y += 1.0 * scale;
        }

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
            cursor_y += 1.2 * scale + custom_lbl_mm;
            texts.push(TextMm {
                text: cfg.bottom_label.trim().to_string(),
                x: total_w / 2.0,
                y: cursor_y,
                font_size_mm: custom_lbl_mm,
                align: "center".into(),
                letter_spacing_mm: 0.05 * scale,
                font_family: cfg.font_family.clone(),
            });
            cursor_y += custom_lbl_mm * 0.25;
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
            normalized_data: mat.normalized,
            warning: mat.warning,
        });
    }

    // 5. Industrial Linear 1D (Code-128, GS1-128, Code-39, Code-93, Codabar, ITF, ITF-14, Pharmacode, BC412)
    let enc = match sym {
        "code-128" => industrial::encode_code128(&cfg.data, &cfg.code_set, cfg.light_margin_indicator)?,
        "gs1-128" => industrial::encode_gs1_128(&cfg.data)?,
        "code-39" => industrial::encode_code39(&cfg.data, cfg.include_checksum)?,
        "code-93" => industrial::encode_code93(&cfg.data)?,
        "codabar" => industrial::encode_codabar(&cfg.data)?,
        "interleaved-2of5" => industrial::encode_itf(&cfg.data, cfg.include_checksum)?,
        "itf-14" => industrial::encode_itf14(&cfg.data, cfg.bearer_bars)?,
        "pharmacode" => industrial::encode_pharmacode(&cfg.data)?,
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
    let custom_lbl_mm = (cfg.custom_label_size_pt.clamp(4.0, 48.0) * PT_TO_MM) * scale;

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
        cursor_y += custom_lbl_mm;
        texts.push(TextMm {
            text: cfg.top_label.trim().to_string(),
            x: total_w / 2.0,
            y: cursor_y,
            font_size_mm: custom_lbl_mm,
            align: "center".into(),
            letter_spacing_mm: 0.05 * scale,
            font_family: cfg.font_family.clone(),
        });
        cursor_y += 1.0 * scale;
    }

    if cfg.show_text && !cfg.text_under_barcode {
        cursor_y += font_mm;
        texts.push(TextMm {
            text: enc.display_text.clone(),
            x: total_w / 2.0,
            y: cursor_y,
            font_size_mm: font_mm,
            align: "center".into(),
            letter_spacing_mm: 0.16 * scale,
            font_family: cfg.font_family.clone(),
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
            letter_spacing_mm: 0.18 * scale,
            font_family: cfg.font_family.clone(),
        });
        cursor_y += font_mm * 0.25;
    }

    if !cfg.bottom_label.trim().is_empty() {
        cursor_y += 1.0 * scale + custom_lbl_mm;
        texts.push(TextMm {
            text: cfg.bottom_label.trim().to_string(),
            x: total_w / 2.0,
            y: cursor_y,
            font_size_mm: custom_lbl_mm,
            align: "center".into(),
            letter_spacing_mm: 0.05 * scale,
            font_family: cfg.font_family.clone(),
        });
        cursor_y += custom_lbl_mm * 0.25;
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
    })
}
