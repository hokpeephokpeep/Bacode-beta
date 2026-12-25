use crate::models::{BarcodeConfig, BarcodeGeometry, PrepressReport};
use crate::winfont::{extract_text_outlines_mm_styled, rasterize_outlines_rgba, resolve_font_face, OutlineCmd};
use std::fmt::Write as _;

pub fn is_online_workflow(cfg: &BarcodeConfig) -> bool {
    cfg.output_workflow.eq_ignore_ascii_case("online")
}

fn rel_luminance(rgb: [u8; 3]) -> f64 {
    (0.2126 * rgb[0] as f64 + 0.7152 * rgb[1] as f64 + 0.0722 * rgb[2] as f64) / 255.0
}

pub fn parse_hex_color(hex: &str, fallback: [u8; 3]) -> [u8; 3] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        ) {
            return [r, g, b];
        }
    }
    fallback
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

fn extract_svg_attr(open_tag: &str, attr: &str) -> Option<String> {
    let needle = format!("{}=", attr);
    let mut search_from = 0;
    while let Some(rel) = open_tag[search_from..].find(&needle) {
        let idx = search_from + rel;
        let prev_ok = idx == 0
            || open_tag[..idx]
                .chars()
                .next_back()
                .map(|c| c.is_whitespace())
                .unwrap_or(false);
        if prev_ok {
            let after = &open_tag[idx + needle.len()..];
            if let Some(quote) = after.chars().next().filter(|&c| c == '"' || c == '\'') {
                if let Some(end_q) = after[1..].find(quote) {
                    return Some(after[1..1 + end_q].to_string());
                }
            }
        }
        search_from = idx + needle.len();
    }
    None
}

fn collect_svg_root_attrs(open_tag: &str) -> String {
    let mut attrs = String::new();
    for key in [
        "fill",
        "stroke",
        "stroke-width",
        "stroke-linecap",
        "stroke-linejoin",
        "color",
        "style",
        "xmlns:xlink",
    ] {
        if let Some(val) = extract_svg_attr(open_tag, key) {
            let _ = write!(attrs, r#" {}="{}""#, key, xml_escape(&val));
        }
    }
    attrs
}

fn parse_svg_numeric_attr(val: &str) -> Option<f64> {
    let trimmed = val.trim();
    let end = trimmed
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-' && c != '+')
        .unwrap_or(trimmed.len());
    trimmed[..end].parse::<f64>().ok().filter(|v| *v > 0.0)
}

fn parse_svg_viewbox_and_inner(raw: &str) -> Option<(String, String, String)> {
    let svg_start = raw.find("<svg")?;
    let tag_end_rel = raw[svg_start..].find('>')?;
    let open_tag = &raw[svg_start..svg_start + tag_end_rel + 1];
    let inner_start = svg_start + tag_end_rel + 1;
    let close_pos = raw.rfind("</svg>")?;
    if close_pos < inner_start {
        return None;
    }
    let inner = raw[inner_start..close_pos].trim().to_string();

    let view_box = if let Some(vb) = extract_svg_attr(open_tag, "viewBox") {
        vb
    } else if let (Some(w), Some(h)) = (
        extract_svg_attr(open_tag, "width").and_then(|s| parse_svg_numeric_attr(&s)),
        extract_svg_attr(open_tag, "height").and_then(|s| parse_svg_numeric_attr(&s)),
    ) {
        format!("0 0 {} {}", w, h)
    } else {
        "0 0 24 24".to_string()
    };
    let root_attrs = collect_svg_root_attrs(open_tag);
    Some((view_box, inner, root_attrs))
}

fn base64_encode(bytes: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = if chunk.len() > 1 { chunk[1] as usize } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as usize } else { 0 };
        out.push(TBL[b0 >> 2] as char);
        out.push(TBL[((b0 & 0x03) << 4) | (b1 >> 4)] as char);
        out.push(if chunk.len() > 1 { TBL[((b1 & 0x0f) << 2) | (b2 >> 6)] as char } else { '=' });
        out.push(if chunk.len() > 2 { TBL[b2 & 0x3f] as char } else { '=' });
    }
    out
}

enum LogoAsset {
    Svg { view_box: String, inner: String, root_attrs: String },
    RasterDataUri(String),
}

fn parse_viewbox_dims(vb: &str) -> Option<(f64, f64)> {
    let nums: Vec<f64> = vb
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f64>().ok())
        .collect();
    if nums.len() == 4 {
        Some((nums[2], nums[3]))
    } else {
        None
    }
}

fn load_logo_asset(brand: &str) -> Option<LogoAsset> {
    if brand.is_empty() || brand == "none" {
        return None;
    }
    if !brand.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        let path = std::path::Path::new(brand);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())?;
        return match ext.as_str() {
            "svg" => {
                let txt = std::fs::read_to_string(path).ok()?;
                let (view_box, inner, root_attrs) = parse_svg_viewbox_and_inner(&txt)?;
                Some(LogoAsset::Svg { view_box, inner, root_attrs })
            }
            "png" => {
                let bytes = std::fs::read(path).ok()?;
                Some(LogoAsset::RasterDataUri(format!(
                    "data:image/png;base64,{}",
                    base64_encode(&bytes)
                )))
            }
            "jpg" | "jpeg" => {
                let bytes = std::fs::read(path).ok()?;
                Some(LogoAsset::RasterDataUri(format!(
                    "data:image/jpeg;base64,{}",
                    base64_encode(&bytes)
                )))
            }
            _ => None,
        };
    }
    load_brand_logo_svg(brand).map(|(view_box, inner, root_attrs)| LogoAsset::Svg {
        view_box,
        inner,
        root_attrs,
    })
}

pub fn all_brand_logo_svgs() -> Vec<(&'static str, String)> {
    const BRANDS: &[&str] = &[
        "facebook",
        "instagram",
        "line",
        "tiktok",
        "youtube",
        "x",
        "whatsapp",
        "threads",
        "wechat",
        "github",
        "google",
        "google-maps",
        "promptpay",
        "wifi",
        "hotspot",
        "vcard",
        "website",
        "link",
    ];
    BRANDS
        .iter()
        .filter_map(|&id| load_brand_logo_raw(id).map(|svg| (id, svg)))
        .collect()
}

fn load_brand_logo_raw(brand: &str) -> Option<String> {
    if brand.is_empty()
        || brand == "none"
        || !brand.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return None;
    }

    let rel = format!("assets/logos/{}.svg", brand);
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(dir) = exe_path.parent() {
            let candidate = dir.join(&rel);
            if let Ok(txt) = std::fs::read_to_string(candidate) {
                return Some(txt);
            }
        }
    }
    if let Ok(txt) = std::fs::read_to_string(&rel) {
        return Some(txt);
    }

    let embedded = match brand {
        "facebook" => Some(include_str!("../assets/logos/facebook.svg")),
        "instagram" => Some(include_str!("../assets/logos/instagram.svg")),
        "line" => Some(include_str!("../assets/logos/line.svg")),
        "tiktok" => Some(include_str!("../assets/logos/tiktok.svg")),
        "youtube" => Some(include_str!("../assets/logos/youtube.svg")),
        "x" => Some(include_str!("../assets/logos/x.svg")),
        "whatsapp" => Some(include_str!("../assets/logos/whatsapp.svg")),
        "threads" => Some(include_str!("../assets/logos/threads.svg")),
        "wechat" => Some(include_str!("../assets/logos/wechat.svg")),
        "github" => Some(include_str!("../assets/logos/github.svg")),
        "google" => Some(include_str!("../assets/logos/google.svg")),
        "google-maps" => Some(include_str!("../assets/logos/google-maps.svg")),
        "promptpay" => Some(include_str!("../assets/logos/promptpay.svg")),
        "wifi" => Some(include_str!("../assets/logos/wifi.svg")),
        "hotspot" => Some(include_str!("../assets/logos/hotspot.svg")),
        "vcard" => Some(include_str!("../assets/logos/vcard.svg")),
        "website" => Some(include_str!("../assets/logos/website.svg")),
        "link" => Some(include_str!("../assets/logos/link.svg")),
        _ => None,
    }?;
    Some(embedded.to_string())
}

fn load_brand_logo_svg(brand: &str) -> Option<(String, String, String)> {
    let raw = load_brand_logo_raw(brand)?;
    parse_svg_viewbox_and_inner(&raw)
}

pub fn render_svg(geom: &BarcodeGeometry, cfg: &BarcodeConfig) -> String {
    let mut svg = String::with_capacity(geom.bars.len() * 34 + 640);
    let _ = write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{:.3}mm" height="{:.3}mm" viewBox="0 0 {:.4} {:.4}" shape-rendering="crispEdges">"#,
        geom.width_mm, geom.height_mm, geom.width_mm, geom.height_mm
    );

    let title_meta = if !cfg.comments.trim().is_empty() {
        cfg.comments.trim().to_string()
    } else if !cfg.customer.trim().is_empty() {
        format!("{} - {}", cfg.customer.trim(), geom.normalized_data)
    } else {
        geom.normalized_data.clone()
    };
    let _ = write!(
        svg,
        r#"<title>{}</title><desc>{}</desc><metadata><barcode:info xmlns:barcode="https://bacode.studio/ns" symbology="{}" data="{}" customer="{}" description="{}"/></metadata>"#,
        xml_escape(&title_meta),
        xml_escape(cfg.comments.trim()),
        xml_escape(&cfg.symbology),
        xml_escape(&geom.normalized_data),
        xml_escape(cfg.customer.trim()),
        xml_escape(cfg.comments.trim()),
    );

    svg.push_str(r#"<g id="barcode-artwork">"#);

    if !cfg.transparent_bg {
        let _ = write!(
            svg,
            r#"<rect id="barcode-background" x="0" y="0" width="{:.4}" height="{:.4}" fill="{}"/>"#,
            geom.width_mm,
            geom.height_mm,
            xml_escape(&cfg.back_color)
        );
    }

    svg.push_str(r#"<g id="barcode-symbol">"#);

    if !geom.bars.is_empty() {
        svg.push_str(r#"<path fill=""#);
        svg.push_str(&xml_escape(&cfg.front_color));
        svg.push_str(r#"" d=""#);
        for b in &geom.bars {
            let _ = write!(svg, "M{:.4} {:.4}h{:.4}v{:.4}h-{:.4}z", b.x, b.y, b.w, b.h, b.w);
        }
        svg.push_str(r#""/>"#);
    }

    if !geom.crop_marks.is_empty() {
        svg.push_str(r#"<path stroke=""#);
        svg.push_str(&xml_escape(&cfg.front_color));
        svg.push_str(r#"" stroke-width="0.12" fill="none" d=""#);
        for &(x1, y1, x2, y2) in &geom.crop_marks {
            let _ = write!(svg, "M{:.4} {:.4}L{:.4} {:.4}", x1, y1, x2, y2);
        }
        svg.push_str(r#""/>"#);
    }

    for t in &geom.texts {
        let outlined = if cfg.create_outlines {
            extract_text_outlines_mm_styled(
                &t.text,
                &t.font_family,
                t.font_size_mm,
                t.x,
                t.y,
                &t.align,
                t.letter_spacing_mm,
                t.bold,
            )
        } else {
            None
        };
        if let Some(cmds) = outlined {
            if cmds.is_empty() {
                continue;
            }
            let _ = write!(
                svg,
                r#"<path fill="{}" fill-rule="nonzero" shape-rendering="geometricPrecision" d=""#,
                xml_escape(&cfg.front_color)
            );
            for cmd in cmds {
                match cmd {
                    OutlineCmd::Move(x, y) => {
                        let _ = write!(svg, "M{:.4} {:.4}", x, y);
                    }
                    OutlineCmd::Line(x, y) => {
                        let _ = write!(svg, "L{:.4} {:.4}", x, y);
                    }
                    OutlineCmd::Quad(x1, y1, x, y) => {
                        let _ = write!(svg, "Q{:.4} {:.4} {:.4} {:.4}", x1, y1, x, y);
                    }
                    OutlineCmd::Cubic(x1, y1, x2, y2, x, y) => {
                        let _ = write!(
                            svg,
                            "C{:.4} {:.4} {:.4} {:.4} {:.4} {:.4}",
                            x1, y1, x2, y2, x, y
                        );
                    }
                    OutlineCmd::Close => svg.push('Z'),
                }
            }
            svg.push_str(r#""/>"#);
        } else {
            let anchor = match t.align.as_str() {
                "left" => "start",
                "right" => "end",
                _ => "middle",
            };
            let fallback_weight = if t.bold {
                "700"
            } else if matches!(t.font_family.as_str(), "OCR-B" | "OCR-A") {
                "400"
            } else {
                "600"
            };
            let _ = write!(
                svg,
                r#"<text x="{:.4}" y="{:.4}" fill="{}" font-family="{}" font-size="{:.4}" font-weight="{}" text-anchor="{}" letter-spacing="{:.4}" shape-rendering="geometricPrecision">{}</text>"#,
                t.x,
                t.y,
                xml_escape(&cfg.front_color),
                resolve_font_face(&t.font_family),
                t.font_size_mm,
                fallback_weight,
                anchor,
                t.letter_spacing_mm,
                xml_escape(&t.text)
            );
        }
    }

    svg.push_str("</g>");
    if let Some(ref b) = geom.logo_box {
        if let Some(asset) = load_logo_asset(&cfg.qr_logo) {
            let pad = (b.w * 0.12).min(b.h * 0.12);
            let ix = b.x + pad;
            let iy = b.y + pad;
            let iw = (b.w - 2.0 * pad).max(0.5);
            let ih = (b.h - 2.0 * pad).max(0.5);
            let rx = (b.w * 0.18).max(0.4);
            match asset {
                LogoAsset::Svg { view_box: vb, inner, root_attrs } => {
                    let (svg_w, svg_h) = if cfg.qr_logo == "promptpay" {
                        match parse_viewbox_dims(&vb) {
                            Some((vb_w, vb_h)) if vb_h > 0.0 && vb_w > vb_h => (ih * (vb_w / vb_h), ih),
                            _ => (iw, ih),
                        }
                    } else {
                        (iw, ih)
                    };
                    let _ = write!(
                        svg,
                        r##"<g id="barcode-logo"><rect x="{:.4}" y="{:.4}" width="{:.4}" height="{:.4}" rx="{:.4}" fill="#FFFFFF"/><svg x="{:.4}" y="{:.4}" width="{:.4}" height="{:.4}" viewBox="{}" preserveAspectRatio="xMidYMid meet" shape-rendering="geometricPrecision"{}>{}</svg></g>"##,
                        b.x, b.y, b.w, b.h, rx, ix, iy, svg_w, svg_h, xml_escape(&vb), root_attrs, inner
                    );
                }
                LogoAsset::RasterDataUri(uri) => {
                    let _ = write!(
                        svg,
                        r##"<g id="barcode-logo"><rect x="{:.4}" y="{:.4}" width="{:.4}" height="{:.4}" rx="{:.4}" fill="#FFFFFF"/><image x="{:.4}" y="{:.4}" width="{:.4}" height="{:.4}" preserveAspectRatio="xMidYMid meet" href="{}"/></g>"##,
                        b.x, b.y, b.w, b.h, rx, ix, iy, iw, ih, uri
                    );
                }
            }
        }
    }
    svg.push_str("</g></svg>");
    svg
}

fn dist_sq_to_segment(px: f64, py: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len_sq = dx * dx + dy * dy;
    let t = if len_sq <= 1e-9 {
        0.0
    } else {
        (((px - x0) * dx + (py - y0) * dy) / len_sq).clamp(0.0, 1.0)
    };
    let cx = x0 + t * dx;
    let cy = y0 + t * dy;
    (px - cx) * (px - cx) + (py - cy) * (py - cy)
}

fn blend_pixel(buf: &mut [u8], width: u32, height: u32, x: i32, y: i32, fg: [u8; 3], cov: f64) {
    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 || cov <= 0.0 {
        return;
    }
    let idx = ((y as u32 * width + x as u32) * 4) as usize;
    let a_fg = cov.clamp(0.0, 1.0);
    let dst_a = (buf[idx + 3] as f64) / 255.0;
    let out_a = a_fg + dst_a * (1.0 - a_fg);
    if out_a > 1e-5 {
        for c in 0..3 {
            let src_c = (fg[c] as f64) / 255.0;
            let dst_c = (buf[idx + c] as f64) / 255.0;
            let out_c = (src_c * a_fg + dst_c * dst_a * (1.0 - a_fg)) / out_a;
            buf[idx + c] = (out_c * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        buf[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

fn draw_capsule_stroke(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    radius: f64,
    fg: [u8; 3],
) {
    let min_x = (x0.min(x1) - radius - 1.5).floor() as i32;
    let max_x = (x0.max(x1) + radius + 1.5).ceil() as i32;
    let min_y = (y0.min(y1) - radius - 1.5).floor() as i32;
    let max_y = (y0.max(y1) + radius + 1.5).ceil() as i32;

    for py in min_y..=max_y {
        for px in min_x..=max_x {
            let d = dist_sq_to_segment(px as f64 + 0.5, py as f64 + 0.5, x0, y0, x1, y1).sqrt();
            let cov = (radius + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_pixel(buf, w, h, px, py, fg, cov);
            }
        }
    }
}

/// Renders an RGBA buffer `(rgba_bytes, pixel_width, pixel_height)` at `cfg.resolution_dpi`
pub fn rasterize_rgba(geom: &BarcodeGeometry, cfg: &BarcodeConfig) -> (Vec<u8>, u32, u32) {
    let dpi = cfg.resolution_dpi.clamp(72.0, 2400.0);
    let px_per_mm = dpi / 25.4;
    let pw = ((geom.width_mm * px_per_mm).round() as u32).clamp(16, 12000);
    let ph = ((geom.height_mm * px_per_mm).round() as u32).clamp(16, 12000);

    let fg = parse_hex_color(&cfg.front_color, [0, 0, 0]);
    let bg = parse_hex_color(&cfg.back_color, [255, 255, 255]);

    let mut rgba = vec![0u8; (pw * ph * 4) as usize];
    if !cfg.transparent_bg {
        for chunk in rgba.chunks_exact_mut(4) {
            chunk[0] = bg[0];
            chunk[1] = bg[1];
            chunk[2] = bg[2];
            chunk[3] = 255;
        }
    }

    // Draw crisp pixel-snapped bars (crucial for 1D/2D scanner decodability!)
    for b in &geom.bars {
        let x0 = (b.x * px_per_mm).round().max(0.0) as u32;
        let x1 = ((b.x + b.w) * px_per_mm).round().max((x0 + 1) as f64).min(pw as f64) as u32;
        let y0 = (b.y * px_per_mm).round().max(0.0) as u32;
        let y1 = ((b.y + b.h) * px_per_mm).round().max((y0 + 1) as f64).min(ph as f64) as u32;

        for y in y0..y1 {
            let row_start = (y * pw) as usize;
            for x in x0..x1 {
                let idx = (row_start + x as usize) * 4;
                rgba[idx] = fg[0];
                rgba[idx + 1] = fg[1];
                rgba[idx + 2] = fg[2];
                rgba[idx + 3] = 255;
            }
        }
    }

    // Draw crop marks
    for &(lx0, ly0, lx1, ly1) in &geom.crop_marks {
        draw_capsule_stroke(
            &mut rgba,
            pw,
            ph,
            lx0 * px_per_mm,
            ly0 * px_per_mm,
            lx1 * px_per_mm,
            ly1 * px_per_mm,
            (0.06 * px_per_mm).max(0.5),
            fg,
        );
    }

    // Rasterize exact vector outlines at 8x8 supersampling (100% identical to SVG/PDF/EPS)
    for t in &geom.texts {
        if let Some(cmds) = extract_text_outlines_mm_styled(
            &t.text,
            &t.font_family,
            t.font_size_mm,
            t.x,
            t.y,
            &t.align,
            t.letter_spacing_mm,
            t.bold,
        ) {
            rasterize_outlines_rgba(&mut rgba, pw, ph, &cmds, px_per_mm, fg);
        }
    }

    (rgba, pw, ph)
}

pub fn render_png(geom: &BarcodeGeometry, cfg: &BarcodeConfig) -> Result<Vec<u8>, String> {
    let (rgba, pw, ph) = rasterize_rgba(geom, cfg);
    let fg = parse_hex_color(&cfg.front_color, [0, 0, 0]);
    let bg = parse_hex_color(&cfg.back_color, [255, 255, 255]);
    let fg_is_gray = fg[0] == fg[1] && fg[1] == fg[2];
    let bg_is_gray = bg[0] == bg[1] && bg[1] == bg[2];
    // Online RGB workflow always exports RGB/RGBA; Print workflow uses Grayscale for K100/gray assets
    let use_grayscale = !is_online_workflow(cfg)
        && (cfg.k100_overprint || (fg_is_gray && (cfg.transparent_bg || bg_is_gray)));

    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, pw, ph);
        encoder.set_depth(png::BitDepth::Eight);
        let ppm = ((cfg.resolution_dpi.clamp(72.0, 2400.0) / 0.0254).round()) as u32;
        encoder.set_pixel_dims(Some(png::PixelDimensions {
            xppu: ppm,
            yppu: ppm,
            unit: png::Unit::Meter,
        }));

        let _ = encoder.add_itxt_chunk("Software".into(), "Bacode Studio".into());
        let _ = encoder.add_itxt_chunk("Barcode-Symbology".into(), cfg.symbology.clone());
        let _ = encoder.add_itxt_chunk("Barcode-Data".into(), geom.normalized_data.clone());
        if !cfg.customer.trim().is_empty() {
            let _ = encoder.add_itxt_chunk("Author".into(), cfg.customer.trim().to_string());
        }
        if !cfg.comments.trim().is_empty() {
            let _ = encoder.add_itxt_chunk("Description".into(), cfg.comments.trim().to_string());
            let _ = encoder.add_itxt_chunk("Title".into(), cfg.comments.trim().to_string());
        } else {
            let _ = encoder.add_itxt_chunk("Title".into(), geom.normalized_data.clone());
        }

        if use_grayscale {
            if cfg.transparent_bg {
                encoder.set_color(png::ColorType::GrayscaleAlpha);
                let mut ga = Vec::with_capacity((pw * ph * 2) as usize);
                for px in rgba.chunks_exact(4) {
                    let lum = (0.299 * px[0] as f64 + 0.587 * px[1] as f64 + 0.114 * px[2] as f64)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    ga.push(lum);
                    ga.push(px[3]);
                }
                let mut writer = encoder.write_header().map_err(|e| format!("PNG header error: {}", e))?;
                writer.write_image_data(&ga).map_err(|e| format!("PNG data error: {}", e))?;
            } else {
                encoder.set_color(png::ColorType::Grayscale);
                let mut gray = Vec::with_capacity((pw * ph) as usize);
                for px in rgba.chunks_exact(4) {
                    let lum = (0.299 * px[0] as f64 + 0.587 * px[1] as f64 + 0.114 * px[2] as f64)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    gray.push(lum);
                }
                let mut writer = encoder.write_header().map_err(|e| format!("PNG header error: {}", e))?;
                writer.write_image_data(&gray).map_err(|e| format!("PNG data error: {}", e))?;
            }
        } else {
            encoder.set_color(png::ColorType::Rgba);
            let mut writer = encoder.write_header().map_err(|e| format!("PNG header error: {}", e))?;
            writer.write_image_data(&rgba).map_err(|e| format!("PNG data error: {}", e))?;
        }
    }
    Ok(out)
}

fn rgb_to_cmyk(rgb: [u8; 3]) -> (f64, f64, f64, f64) {
    if rgb[0] == rgb[1] && rgb[1] == rgb[2] {
        return (0.0, 0.0, 0.0, 1.0 - (rgb[0] as f64 / 255.0));
    }
    let r = rgb[0] as f64 / 255.0;
    let g = rgb[1] as f64 / 255.0;
    let b = rgb[2] as f64 / 255.0;
    let k = 1.0 - r.max(g).max(b);
    if k >= 1.0 - 1e-6 {
        return (0.0, 0.0, 0.0, 1.0);
    }
    let denom = 1.0 - k;
    ((1.0 - r - k) / denom, (1.0 - g - k) / denom, (1.0 - b - k) / denom, k)
}

// ============================================================================
// PURE-RUST VECTOR PDF 1.4 & ENCAPSULATED POSTSCRIPT (EPS) PREPRESS EXPORTERS
// ============================================================================

fn ps_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '(' | ')' | '\\') {
            out.push('\\');
        }
        if (c as u32) < 128 {
            out.push(c);
        } else {
            out.push('?');
        }
    }
    out
}

pub fn render_eps(geom: &BarcodeGeometry, cfg: &BarcodeConfig) -> String {
    let mm_to_pt = 72.0 / 25.4;
    let w_pt = geom.width_mm * mm_to_pt;
    let h_pt = geom.height_mm * mm_to_pt;
    let fg = parse_hex_color(&cfg.front_color, [0, 0, 0]);
    let bg = parse_hex_color(&cfg.back_color, [255, 255, 255]);

    let online = is_online_workflow(cfg);
    let mut eps = String::with_capacity(geom.bars.len() * 40 + 512);
    let _ = writeln!(eps, "%!PS-Adobe-3.0 EPSF-3.0");
    let _ = writeln!(eps, "%%Creator: Bacode Studio (Rust)");
    let eps_title = if !cfg.comments.trim().is_empty() {
        cfg.comments.trim()
    } else {
        geom.normalized_data.as_str()
    };
    let _ = writeln!(eps, "%%Title: ({})", ps_escape(eps_title));
    let _ = writeln!(eps, "%%Subject: ({} | {})", ps_escape(&cfg.symbology), ps_escape(&geom.normalized_data));
    if !cfg.customer.trim().is_empty() {
        let _ = writeln!(eps, "%%For: ({})", ps_escape(cfg.customer.trim()));
    }
    let _ = writeln!(eps, "%%BoundingBox: 0 0 {} {}", w_pt.ceil() as i32, h_pt.ceil() as i32);
    let _ = writeln!(eps, "%%HiResBoundingBox: 0.0000 0.0000 {:.4} {:.4}", w_pt, h_pt);
    if !online && cfg.k100_overprint {
        let _ = writeln!(eps, "%%DocumentProcessColors: Black");
    }
    let _ = writeln!(eps, "%%EndComments");

    if online {
        if !cfg.transparent_bg {
            let _ = writeln!(
                eps,
                "{:.4} {:.4} {:.4} setrgbcolor 0 0 {:.4} {:.4} rectfill",
                bg[0] as f64 / 255.0,
                bg[1] as f64 / 255.0,
                bg[2] as f64 / 255.0,
                w_pt,
                h_pt
            );
        }
        let _ = writeln!(
            eps,
            "{:.4} {:.4} {:.4} setrgbcolor",
            fg[0] as f64 / 255.0,
            fg[1] as f64 / 255.0,
            fg[2] as f64 / 255.0
        );
    } else {
        if !cfg.transparent_bg {
            let (bc, bm, by, bk) = rgb_to_cmyk(bg);
            let _ = writeln!(
                eps,
                "false setoverprint {:.4} {:.4} {:.4} {:.4} setcmykcolor 0 0 {:.4} {:.4} rectfill",
                bc, bm, by, bk, w_pt, h_pt
            );
        }

        let (fc, fm, fy, fk) = if cfg.k100_overprint {
            (0.0, 0.0, 0.0, 1.0)
        } else {
            rgb_to_cmyk(fg)
        };
        if cfg.k100_overprint {
            let _ = writeln!(eps, "true setoverprint");
        }
        let _ = writeln!(eps, "{:.4} {:.4} {:.4} {:.4} setcmykcolor", fc, fm, fy, fk);
    }

    for b in &geom.bars {
        let x = b.x * mm_to_pt;
        let y = (geom.height_mm - b.y - b.h) * mm_to_pt;
        let _ = writeln!(eps, "{:.4} {:.4} {:.4} {:.4} rectfill", x, y, b.w * mm_to_pt, b.h * mm_to_pt);
    }

    for t in &geom.texts {
        if let Some(cmds) = extract_text_outlines_mm_styled(
            &t.text,
            &t.font_family,
            t.font_size_mm,
            t.x,
            t.y,
            &t.align,
            t.letter_spacing_mm,
            t.bold,
        ) {
            if cmds.is_empty() {
                continue;
            }
            let _ = writeln!(eps, "newpath");
            let mut cur_x = 0.0;
            let mut cur_y = 0.0;
            for cmd in cmds {
                match cmd {
                    OutlineCmd::Move(x, y) => {
                        cur_x = x;
                        cur_y = y;
                        let _ = writeln!(eps, "{:.4} {:.4} moveto", x * mm_to_pt, (geom.height_mm - y) * mm_to_pt);
                    }
                    OutlineCmd::Line(x, y) => {
                        cur_x = x;
                        cur_y = y;
                        let _ = writeln!(eps, "{:.4} {:.4} lineto", x * mm_to_pt, (geom.height_mm - y) * mm_to_pt);
                    }
                    OutlineCmd::Quad(qx, qy, x, y) => {
                        let c1x = cur_x + (2.0 / 3.0) * (qx - cur_x);
                        let c1y = cur_y + (2.0 / 3.0) * (qy - cur_y);
                        let c2x = x + (2.0 / 3.0) * (qx - x);
                        let c2y = y + (2.0 / 3.0) * (qy - y);
                        cur_x = x;
                        cur_y = y;
                        let _ = writeln!(
                            eps,
                            "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} curveto",
                            c1x * mm_to_pt,
                            (geom.height_mm - c1y) * mm_to_pt,
                            c2x * mm_to_pt,
                            (geom.height_mm - c2y) * mm_to_pt,
                            x * mm_to_pt,
                            (geom.height_mm - y) * mm_to_pt
                        );
                    }
                    OutlineCmd::Cubic(x1, y1, x2, y2, x, y) => {
                        cur_x = x;
                        cur_y = y;
                        let _ = writeln!(
                            eps,
                            "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} curveto",
                            x1 * mm_to_pt,
                            (geom.height_mm - y1) * mm_to_pt,
                            x2 * mm_to_pt,
                            (geom.height_mm - y2) * mm_to_pt,
                            x * mm_to_pt,
                            (geom.height_mm - y) * mm_to_pt
                        );
                    }
                    OutlineCmd::Close => {
                        let _ = writeln!(eps, "closepath");
                    }
                }
            }
            let _ = writeln!(eps, "fill");
        }
    }

    let _ = writeln!(eps, "showpage");
    let _ = writeln!(eps, "%%EOF");
    eps
}

pub fn render_pdf(geom: &BarcodeGeometry, cfg: &BarcodeConfig) -> Vec<u8> {
    let mm_to_pt = 72.0 / 25.4;
    let w_pt = geom.width_mm * mm_to_pt;
    let h_pt = geom.height_mm * mm_to_pt;
    let fg = parse_hex_color(&cfg.front_color, [0, 0, 0]);
    let bg = parse_hex_color(&cfg.back_color, [255, 255, 255]);

    let online = is_online_workflow(cfg);
    let mut stream = String::with_capacity(geom.bars.len() * 36 + 512);
    if online {
        if !cfg.transparent_bg {
            let _ = writeln!(
                stream,
                "{:.4} {:.4} {:.4} rg 0 0 {:.4} {:.4} re f",
                bg[0] as f64 / 255.0,
                bg[1] as f64 / 255.0,
                bg[2] as f64 / 255.0,
                w_pt,
                h_pt
            );
        }
        let _ = writeln!(
            stream,
            "{:.4} {:.4} {:.4} rg",
            fg[0] as f64 / 255.0,
            fg[1] as f64 / 255.0,
            fg[2] as f64 / 255.0
        );
    } else {
        // Opaque knockout background panel (drawn before overprint /GSop)
        if !cfg.transparent_bg {
            let (bc, bm, by, bk) = rgb_to_cmyk(bg);
            let _ = writeln!(
                stream,
                "{:.4} {:.4} {:.4} {:.4} k 0 0 {:.4} {:.4} re f",
                bc, bm, by, bk, w_pt, h_pt
            );
        }
        let (fc, fm, fy, fk) = if cfg.k100_overprint {
            (0.0, 0.0, 0.0, 1.0)
        } else {
            rgb_to_cmyk(fg)
        };
        if cfg.k100_overprint {
            let _ = writeln!(stream, "/GSop gs");
        }
        // Fill-only CMYK on barcode bars (no stroke operator on bars)
        let _ = writeln!(stream, "{:.4} {:.4} {:.4} {:.4} k", fc, fm, fy, fk);
    }

    for b in &geom.bars {
        let x = b.x * mm_to_pt;
        let y = (geom.height_mm - b.y - b.h) * mm_to_pt;
        let _ = writeln!(stream, "{:.4} {:.4} {:.4} {:.4} re f", x, y, b.w * mm_to_pt, b.h * mm_to_pt);
    }

    if !geom.crop_marks.is_empty() {
        if online {
            let _ = writeln!(
                stream,
                "{:.4} {:.4} {:.4} RG 0.35 w",
                fg[0] as f64 / 255.0,
                fg[1] as f64 / 255.0,
                fg[2] as f64 / 255.0
            );
        } else {
            let (fc, fm, fy, fk) = if cfg.k100_overprint {
                (0.0, 0.0, 0.0, 1.0)
            } else {
                rgb_to_cmyk(fg)
            };
            let _ = writeln!(stream, "{:.4} {:.4} {:.4} {:.4} K 0.35 w", fc, fm, fy, fk);
        }
        for &(x1, y1, x2, y2) in &geom.crop_marks {
            let _ = writeln!(
                stream,
                "{:.4} {:.4} m {:.4} {:.4} l S",
                x1 * mm_to_pt,
                (geom.height_mm - y1) * mm_to_pt,
                x2 * mm_to_pt,
                (geom.height_mm - y2) * mm_to_pt
            );
        }
    }

    for t in &geom.texts {
        if let Some(cmds) = extract_text_outlines_mm_styled(
            &t.text,
            &t.font_family,
            t.font_size_mm,
            t.x,
            t.y,
            &t.align,
            t.letter_spacing_mm,
            t.bold,
        ) {
            if cmds.is_empty() {
                continue;
            }
            let mut cur_x = 0.0;
            let mut cur_y = 0.0;
            for cmd in cmds {
                match cmd {
                    OutlineCmd::Move(x, y) => {
                        cur_x = x;
                        cur_y = y;
                        let _ = writeln!(stream, "{:.4} {:.4} m", x * mm_to_pt, (geom.height_mm - y) * mm_to_pt);
                    }
                    OutlineCmd::Line(x, y) => {
                        cur_x = x;
                        cur_y = y;
                        let _ = writeln!(stream, "{:.4} {:.4} l", x * mm_to_pt, (geom.height_mm - y) * mm_to_pt);
                    }
                    OutlineCmd::Quad(qx, qy, x, y) => {
                        let c1x = cur_x + (2.0 / 3.0) * (qx - cur_x);
                        let c1y = cur_y + (2.0 / 3.0) * (qy - cur_y);
                        let c2x = x + (2.0 / 3.0) * (qx - x);
                        let c2y = y + (2.0 / 3.0) * (qy - y);
                        cur_x = x;
                        cur_y = y;
                        let _ = writeln!(
                            stream,
                            "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} c",
                            c1x * mm_to_pt,
                            (geom.height_mm - c1y) * mm_to_pt,
                            c2x * mm_to_pt,
                            (geom.height_mm - c2y) * mm_to_pt,
                            x * mm_to_pt,
                            (geom.height_mm - y) * mm_to_pt
                        );
                    }
                    OutlineCmd::Cubic(x1, y1, x2, y2, x, y) => {
                        cur_x = x;
                        cur_y = y;
                        let _ = writeln!(
                            stream,
                            "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} c",
                            x1 * mm_to_pt,
                            (geom.height_mm - y1) * mm_to_pt,
                            x2 * mm_to_pt,
                            (geom.height_mm - y2) * mm_to_pt,
                            x * mm_to_pt,
                            (geom.height_mm - y) * mm_to_pt
                        );
                    }
                    OutlineCmd::Close => {
                        let _ = writeln!(stream, "h");
                    }
                }
            }
            let _ = writeln!(stream, "f");
        }
    }

    // Assemble valid PDF 1.4 xref byte offsets
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets = Vec::new();
    let push_obj = |buf: &mut Vec<u8>, offs: &mut Vec<usize>, id: usize, body: &str| {
        offs.push(buf.len());
        buf.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", id, body).as_bytes());
    };

    push_obj(&mut pdf, &mut offsets, 1, "<< /Type /Catalog /Pages 2 0 R >>");
    push_obj(&mut pdf, &mut offsets, 2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    push_obj(
        &mut pdf,
        &mut offsets,
        3,
        &format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.4} {:.4}] /Resources << /ExtGState << /GSop << /Type /ExtGState /OP true /op true /OPM 1 >> >> /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
            w_pt, h_pt
        ),
    );
    push_obj(
        &mut pdf,
        &mut offsets,
        4,
        &format!("<< /Length {} >>\nstream\n{}endstream", stream.len(), stream),
    );
    push_obj(
        &mut pdf,
        &mut offsets,
        5,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>",
    );
    let pdf_title = if !cfg.comments.trim().is_empty() {
        cfg.comments.trim()
    } else {
        geom.normalized_data.as_str()
    };
    push_obj(
        &mut pdf,
        &mut offsets,
        6,
        &format!(
            "<< /Title ({}) /Subject ({} | {}) /Author ({}) /Keywords ({}) /Creator (Bacode Studio) >>",
            ps_escape(pdf_title),
            ps_escape(&cfg.symbology),
            ps_escape(&geom.normalized_data),
            ps_escape(cfg.customer.trim()),
            ps_escape(&format!("{}, {}", cfg.symbology, geom.normalized_data))
        ),
    );

    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for off in offsets {
        pdf.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size 7 /Root 1 0 R /Info 6 0 R >>\nstartxref\n{}\n%%EOF\n",
            xref_pos
        )
        .as_bytes(),
    );
    pdf
}

/// Inspects export properties against prepress and color-workflow requirements.
pub fn inspect_export(geom: &BarcodeGeometry, cfg: &BarcodeConfig, format: &str) -> PrepressReport {
    let fmt = format.to_lowercase();
    let online = is_online_workflow(cfg);
    let fg = parse_hex_color(&cfg.front_color, [0, 0, 0]);
    let bg = parse_hex_color(&cfg.back_color, [255, 255, 255]);
    let fg_is_gray = fg[0] == fg[1] && fg[1] == fg[2];
    let bg_is_gray = bg[0] == bg[1] && bg[1] == bg[2];
    let bg_lum = rel_luminance(bg);
    let fg_lum = rel_luminance(fg);
    let is_light_bg = bg_lum >= 0.80;

    let is_vector_prepress = matches!(fmt.as_str(), "pdf" | "eps");
    let is_vector = matches!(fmt.as_str(), "pdf" | "eps" | "svg");

    let color_space = if online {
        "RGB (sRGB)".to_string()
    } else if is_vector_prepress {
        if cfg.k100_overprint {
            "CMYK (0/0/0/100 K100)".to_string()
        } else {
            "CMYK".to_string()
        }
    } else if fmt == "png" && (cfg.k100_overprint || (fg_is_gray && (cfg.transparent_bg || bg_is_gray))) {
        "Grayscale (no CMYK/overprint)".to_string()
    } else {
        "RGB (sRGB - no CMYK/overprint)".to_string()
    };

    let overprint_fill = !online && cfg.k100_overprint;
    let overprint_preserved = overprint_fill && is_vector_prepress;
    let no_rich_black_bars = !online && cfg.k100_overprint && is_vector_prepress;
    let quiet_zone_knockout = !cfg.transparent_bg && is_light_bg;
    let vector_geometry_preserved = is_vector && geom.width_mm > 0.0 && geom.height_mm > 0.0;

    let mut warnings = Vec::new();
    if !online && !is_vector_prepress {
        warnings.push(format!(
            "{} does not preserve CMYK separations or PDF overprint; export PDF for prepress print output.",
            fmt.to_uppercase()
        ));
    }
    if online && cfg.k100_overprint {
        warnings.push(
            "Online RGB workflow active: print K100 overprint settings do not apply to this RGB asset.".into(),
        );
    }
    if cfg.transparent_bg {
        if !online && cfg.k100_overprint {
            warnings.push(
                "Transparent background with K100 overprint: ensure a compliant light substrate beneath the quiet zone or use an opaque white knockout panel.".into(),
            );
        } else {
            warnings.push(
                "Transparent background: caller/layout is responsible for providing a high-contrast light background behind the quiet zone.".into(),
            );
        }
    } else {
        if !is_light_bg {
            warnings.push(
                "Non-white or dark background may reduce scanner readability in the quiet zone.".into(),
            );
        }
        let contrast = (bg_lum + 0.05) / (fg_lum + 0.05);
        if contrast < 4.5 {
            warnings.push(format!(
                "Low foreground/background contrast ({:.1}:1); dark bars on a light background are recommended.",
                contrast
            ));
        }
    }

    let prepress_verified = !online
        && is_vector_prepress
        && cfg.k100_overprint
        && quiet_zone_knockout
        && vector_geometry_preserved;

    PrepressReport {
        workflow: if online { "online".into() } else { "print".into() },
        format: fmt,
        color_space,
        overprint_fill,
        overprint_preserved,
        no_rich_black_bars,
        no_bar_strokes: true,
        quiet_zone_knockout,
        vector_geometry_preserved,
        prepress_verified,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoders::build_geometry;

    #[test]
    fn print_pdf_preserves_k100_overprint_knockout_and_no_bar_stroke() {
        let cfg = BarcodeConfig::default(); // print, k100_overprint=true, transparent_bg=false
        let geom = build_geometry(&cfg).unwrap();
        let pdf_bytes = render_pdf(&geom, &cfg);
        let pdf_str = String::from_utf8_lossy(&pdf_bytes);

        assert!(pdf_str.contains("/GSop << /Type /ExtGState /OP true /op true /OPM 1 >>"));
        assert!(pdf_str.contains("/GSop gs\n0.0000 0.0000 0.0000 1.0000 k\n"));
        // Opaque white knockout drawn before /GSop
        let bg_pos = pdf_str.find("0.0000 0.0000 0.0000 0.0000 k").unwrap();
        let gs_pos = pdf_str.find("/GSop gs").unwrap();
        assert!(bg_pos < gs_pos);
        // No stroke color 'K' when crop marks are off
        assert!(!pdf_str.contains(" K"));

        let rep = inspect_export(&geom, &cfg, "pdf");
        assert!(rep.prepress_verified);
        assert!(rep.overprint_preserved);
        assert!(rep.quiet_zone_knockout);
        assert!(rep.warnings.is_empty());
    }

    #[test]
    fn print_svg_and_transparent_report_limitations() {
        let mut cfg = BarcodeConfig::default();
        cfg.transparent_bg = true;
        let geom = build_geometry(&cfg).unwrap();

        let svg_rep = inspect_export(&geom, &cfg, "svg");
        assert!(!svg_rep.prepress_verified);
        assert!(!svg_rep.overprint_preserved);
        assert!(svg_rep.warnings.len() >= 2);

        let pdf_rep = inspect_export(&geom, &cfg, "pdf");
        assert!(!pdf_rep.prepress_verified);
        assert!(!pdf_rep.quiet_zone_knockout);
        assert!(!pdf_rep.warnings.is_empty());
    }

    #[test]
    fn online_rgb_workflow_uses_rgb_and_no_overprint() {
        let mut cfg = BarcodeConfig::default();
        cfg.output_workflow = "online".into();
        let geom = build_geometry(&cfg).unwrap();

        let pdf_bytes = render_pdf(&geom, &cfg);
        let pdf_str = String::from_utf8_lossy(&pdf_bytes);
        assert!(!pdf_str.contains("/GSop gs"));
        assert!(pdf_str.contains("0.0000 0.0000 0.0000 rg"));

        let eps = render_eps(&geom, &cfg);
        assert!(!eps.contains("setoverprint"));
        assert!(eps.contains("setrgbcolor"));

        let rep = inspect_export(&geom, &cfg, "png");
        assert_eq!(rep.workflow, "online");
        assert_eq!(rep.color_space, "RGB (sRGB)");
        assert!(!rep.overprint_fill);
        assert!(!rep.prepress_verified);
    }

    #[test]
    fn svg_groups_background_and_symbol_by_default() {
        let cfg = BarcodeConfig::default();
        let geom = build_geometry(&cfg).unwrap();
        let svg = render_svg(&geom, &cfg);
        assert!(svg.contains(r#"<g id="barcode-artwork">"#));
        assert!(svg.contains(r#"<rect id="barcode-background""#));
        assert!(svg.contains(r#"<g id="barcode-symbol">"#));
        assert!(svg.ends_with("</g></g></svg>"));
    }

    #[test]
    fn qr_center_brand_logo_renders_pantone_svg_and_ec_h() {
        let mut cfg = BarcodeConfig::default();
        cfg.symbology = "qr-code".into();
        cfg.data = "https://line.me/R/ti/p/@demo".into();
        cfg.ec_level = "M".into();
        cfg.qr_logo = "line".into();
        let geom = build_geometry(&cfg).unwrap();
        assert!(geom.logo_box.is_some());
        assert!(geom.warning.as_deref().unwrap_or("").contains("Level H"));
        let svg = render_svg(&geom, &cfg);
        assert!(svg.contains(r#"<g id="barcode-logo">"#));
        assert!(svg.to_ascii_lowercase().contains("#06c755"));
    }

    #[test]
    fn qr_promptpay_logo_allows_side_tip_overshoot() {
        let mut cfg = BarcodeConfig::default();
        cfg.symbology = "qr-code".into();
        cfg.data = "00020101021129370016A000000677010111011300668123456785802TH53037646304ABCD".into();
        cfg.qr_logo = "promptpay".into();
        let geom = build_geometry(&cfg).unwrap();
        let b = geom.logo_box.as_ref().expect("promptpay logo_box");
        let pad = (b.w * 0.12).min(b.h * 0.12);
        let ih = (b.h - 2.0 * pad).max(0.5);
        let expected_w = ih * (31.61 / 24.0);
        let svg = render_svg(&geom, &cfg);
        let expected_attr = format!(r#"width="{:.4}" height="{:.4}" viewBox="0 0 31.61 24""#, expected_w, ih);
        assert!(svg.contains(&expected_attr), "expected overshoot width in svg: {}", expected_attr);
    }

    #[test]
    fn custom_svg_preserves_root_fill_attribute() {
        let raw = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#0866FF"><circle cx="12" cy="12" r="10"/></svg>"##;
        let (vb, inner, root_attrs) = parse_svg_viewbox_and_inner(raw).unwrap();
        assert_eq!(vb, "0 0 24 24");
        assert!(inner.contains("<circle"));
        assert!(root_attrs.contains(r##"fill="#0866FF""##));
    }

    #[test]
    fn svg_create_outlines_toggle_and_price_label_font() {
        let mut cfg = BarcodeConfig::default();
        cfg.symbology = "ean-13".into();
        cfg.data = "8857200707558".into();
        cfg.bottom_label = "50.-".into();
        cfg.bottom_label_font_family = "Prompt".into();
        cfg.bottom_label_bold = true;
        cfg.create_outlines = true;
        let geom = build_geometry(&cfg).unwrap();
        let svg_outlined = render_svg(&geom, &cfg);
        assert!(svg_outlined.contains(r#"fill-rule="nonzero""#));
        assert!(!svg_outlined.contains("<text "));

        cfg.create_outlines = false;
        let svg_editable = render_svg(&geom, &cfg);
        assert!(svg_editable.contains("<text "));
        assert!(svg_editable.contains("50.-"));
        assert!(svg_editable.contains(r#"font-weight="700""#));
    }

    #[test]
    fn export_formats_embed_metadata() {
        let mut cfg = BarcodeConfig::default();
        cfg.symbology = "ean-13".into();
        cfg.data = "8857200707558".into();
        cfg.customer = "Test Brand".into();
        cfg.comments = "Salted King Mackerel · GS1 Thailand".into();
        let geom = build_geometry(&cfg).unwrap();

        let svg = render_svg(&geom, &cfg);
        assert!(svg.contains("<metadata>"));
        assert!(svg.contains("Salted King Mackerel"));
        assert!(svg.contains("Test Brand"));

        let eps = render_eps(&geom, &cfg);
        assert!(eps.contains("%%Title: (Salted King Mackerel"));
        assert!(eps.contains("%%For: (Test Brand)"));

        let pdf = String::from_utf8_lossy(&render_pdf(&geom, &cfg)).to_string();
        assert!(pdf.contains("/Info 6 0 R"));
        assert!(pdf.contains("/Title (Salted King Mackerel"));

        let png = render_png(&geom, &cfg).unwrap();
        assert!(png.windows(4).any(|w| w == b"iTXt"));
    }
}
