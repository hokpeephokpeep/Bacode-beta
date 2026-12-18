use crate::models::{BarcodeConfig, BarcodeGeometry};
use crate::winfont::{extract_text_outlines_mm, rasterize_outlines_rgba, resolve_font_face, OutlineCmd};
use std::fmt::Write as _;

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

pub fn render_svg(geom: &BarcodeGeometry, cfg: &BarcodeConfig) -> String {
    let mut svg = String::with_capacity(geom.bars.len() * 34 + 640);
    let _ = write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{:.3}mm" height="{:.3}mm" viewBox="0 0 {:.4} {:.4}" shape-rendering="crispEdges">"#,
        geom.width_mm, geom.height_mm, geom.width_mm, geom.height_mm
    );

    if !cfg.transparent_bg {
        let _ = write!(
            svg,
            r#"<rect x="0" y="0" width="{:.4}" height="{:.4}" fill="{}"/>"#,
            geom.width_mm,
            geom.height_mm,
            xml_escape(&cfg.back_color)
        );
    }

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
        if let Some(cmds) = extract_text_outlines_mm(
            &t.text,
            &t.font_family,
            t.font_size_mm,
            t.x,
            t.y,
            &t.align,
            t.letter_spacing_mm,
        ) {
            if cmds.is_empty() {
                continue;
            }
            let _ = write!(
                svg,
                r#"<path fill="{}" shape-rendering="geometricPrecision" d=""#,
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
            let _ = write!(
                svg,
                r#"<text x="{:.4}" y="{:.4}" fill="{}" font-family="{}" font-size="{:.4}" font-weight="600" text-anchor="{}" letter-spacing="{:.4}" shape-rendering="geometricPrecision">{}</text>"#,
                t.x,
                t.y,
                xml_escape(&cfg.front_color),
                resolve_font_face(&t.font_family),
                t.font_size_mm,
                anchor,
                t.letter_spacing_mm,
                xml_escape(&t.text)
            );
        }
    }

    svg.push_str("</svg>");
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

    // Rasterize exact vector outlines at 4x4 supersampling (100% identical to SVG/PDF/EPS)
    for t in &geom.texts {
        if let Some(cmds) = extract_text_outlines_mm(
            &t.text,
            &t.font_family,
            t.font_size_mm,
            t.x,
            t.y,
            &t.align,
            t.letter_spacing_mm,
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
    let use_grayscale = cfg.k100_overprint || (fg_is_gray && (cfg.transparent_bg || bg_is_gray));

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

    let mut eps = String::with_capacity(geom.bars.len() * 40 + 512);
    let _ = writeln!(eps, "%!PS-Adobe-3.0 EPSF-3.0");
    let _ = writeln!(eps, "%%Creator: Bacode Studio (Rust)");
    let _ = writeln!(eps, "%%Title: ({})", ps_escape(&geom.normalized_data));
    let _ = writeln!(eps, "%%BoundingBox: 0 0 {} {}", w_pt.ceil() as i32, h_pt.ceil() as i32);
    let _ = writeln!(eps, "%%HiResBoundingBox: 0.0000 0.0000 {:.4} {:.4}", w_pt, h_pt);
    if cfg.k100_overprint {
        let _ = writeln!(eps, "%%DocumentProcessColors: Black");
    }
    let _ = writeln!(eps, "%%EndComments");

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

    for b in &geom.bars {
        let x = b.x * mm_to_pt;
        let y = (geom.height_mm - b.y - b.h) * mm_to_pt;
        let _ = writeln!(eps, "{:.4} {:.4} {:.4} {:.4} rectfill", x, y, b.w * mm_to_pt, b.h * mm_to_pt);
    }

    for t in &geom.texts {
        if let Some(cmds) = extract_text_outlines_mm(
            &t.text,
            &t.font_family,
            t.font_size_mm,
            t.x,
            t.y,
            &t.align,
            t.letter_spacing_mm,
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

    let mut stream = String::with_capacity(geom.bars.len() * 36 + 512);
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
    let _ = writeln!(
        stream,
        "{:.4} {:.4} {:.4} {:.4} k {:.4} {:.4} {:.4} {:.4} K",
        fc, fm, fy, fk, fc, fm, fy, fk
    );

    for b in &geom.bars {
        let x = b.x * mm_to_pt;
        let y = (geom.height_mm - b.y - b.h) * mm_to_pt;
        let _ = writeln!(stream, "{:.4} {:.4} {:.4} {:.4} re f", x, y, b.w * mm_to_pt, b.h * mm_to_pt);
    }

    if !geom.crop_marks.is_empty() {
        let _ = writeln!(stream, "0.35 w");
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
        if let Some(cmds) = extract_text_outlines_mm(
            &t.text,
            &t.font_family,
            t.font_size_mm,
            t.x,
            t.y,
            &t.align,
            t.letter_spacing_mm,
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

    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for off in offsets {
        pdf.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            xref_pos
        )
        .as_bytes(),
    );
    pdf
}
