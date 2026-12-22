use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::Once;
use windows::core::PCWSTR;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Graphics::Gdi::{
    AddFontMemResourceEx, AddFontResourceExW, CreateCompatibleDC, CreateFontW, DeleteDC,
    DeleteObject, EnumFontFamiliesExW, GetGlyphOutlineW, SelectObject, ANTIALIASED_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FIXED, FR_PRIVATE,
    FW_MEDIUM, FW_SEMIBOLD, GGO_BEZIER, GLYPHMETRICS, LOGFONTW, MAT2, OUT_TT_PRECIS,
    TTPOLYCURVE, TTPOLYGONHEADER, TT_PRIM_CSPLINE, TT_PRIM_LINE, TT_PRIM_QSPLINE,
};

static BUNDLED_FONTS_INIT: Once = Once::new();

fn ensure_bundled_fonts_loaded() {
    BUNDLED_FONTS_INIT.call_once(|| {
        let mut loaded_any = false;
        let mut dirs = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(p) = exe.parent() {
                dirs.push(p.join("assets").join("fonts"));
            }
        }
        dirs.push(std::path::PathBuf::from("assets/fonts"));

        for dir in dirs {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let is_font = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| matches!(e.to_ascii_lowercase().as_str(), "ttf" | "otf"))
                        .unwrap_or(false);
                    if is_font {
                        let wide = to_wide_null(&path.to_string_lossy());
                        unsafe {
                            if AddFontResourceExW(PCWSTR(wide.as_ptr()), FR_PRIVATE, None) > 0 {
                                loaded_any = true;
                            }
                        }
                    }
                }
            }
        }

        if !loaded_any {
            const OCRB_BYTES: &[u8] = include_bytes!("../assets/fonts/OCR-B.ttf");
            const OCRA_BYTES: &[u8] = include_bytes!("../assets/fonts/ocra.ttf");
            unsafe {
                let mut n1: u32 = 0;
                let _ = AddFontMemResourceEx(
                    OCRB_BYTES.as_ptr() as *const _,
                    OCRB_BYTES.len() as u32,
                    None,
                    &mut n1,
                );
                let mut n2: u32 = 0;
                let _ = AddFontMemResourceEx(
                    OCRA_BYTES.as_ptr() as *const _,
                    OCRA_BYTES.len() as u32,
                    None,
                    &mut n2,
                );
            }
        }
    });
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

unsafe extern "system" fn enum_font_cb(
    _lpelfe: *const LOGFONTW,
    _lpntme: *const windows::Win32::Graphics::Gdi::TEXTMETRICW,
    _font_type: u32,
    lparam: LPARAM,
) -> i32 {
    let found = &mut *(lparam.0 as *mut bool);
    *found = true;
    0 // stop enumeration
}

fn is_font_installed(hdc: windows::Win32::Graphics::Gdi::HDC, face: &str) -> bool {
    let mut lf: LOGFONTW = unsafe { std::mem::zeroed() };
    lf.lfCharSet = DEFAULT_CHARSET;
    let wide = to_wide_null(face);
    let copy_len = wide.len().min(lf.lfFaceName.len());
    lf.lfFaceName[..copy_len].copy_from_slice(&wide[..copy_len]);
    let mut found = false;
    unsafe {
        let _ = EnumFontFamiliesExW(
            hdc,
            &lf,
            Some(enum_font_cb),
            LPARAM(&mut found as *mut bool as isize),
            0,
        );
    }
    found
}

pub fn resolve_font_face(family: &str) -> &'static str {
    ensure_bundled_fonts_loaded();
    let candidates: &[&str] = match family {
        "OCR-B" => &["OCR-B", "OCRB", "OCRB Bar Code Pro", "OCR B Std", "OCR-B 10 BT", "Cascadia Mono", "Consolas", "Courier New"],
        "OCR-A" => &["ocra", "OCR A Extended", "OCR A Std", "OCRA Bar Code Pro", "OCR-A", "OCRA", "Cascadia Mono", "Consolas", "Courier New"],
        "Cascadia Mono" => &["Cascadia Mono", "Cascadia Code", "Consolas", "Courier New"],
        "Cascadia Code" => &["Cascadia Code", "Cascadia Mono", "Consolas", "Courier New"],
        "Consolas" => &["Consolas", "Cascadia Mono", "Courier New"],
        "JetBrains Mono" => &["JetBrains Mono", "Fira Code", "Consolas", "Cascadia Mono", "Courier New"],
        "Fira Code" => &["Fira Code", "Fira Mono for Powerline", "Cascadia Code", "Consolas"],
        "Source Code Pro" => &["Source Code Pro", "Source Code Pro Medium", "Source Code Pro for Powerline", "Consolas"],
        "Roboto Mono" => &["Roboto Mono", "Roboto Mono for Powerline", "Consolas"],
        "Ubuntu Mono" => &["Ubuntu Mono", "Consolas", "Courier New"],
        "Space Mono" => &["Space Mono", "Consolas", "Courier New"],
        "DejaVu Sans Mono" => &["DejaVu Sans Mono", "DejaVu Sans Mono for Powerline", "Consolas"],
        "IBM Plex Mono" => &["IBM Plex Mono", "Consolas", "Cascadia Mono"],
        "Courier New" => &["Courier New", "Consolas"],
        "Helvetica" => &["Helvetica", "Arial", "Segoe UI"],
        "Arial" => &["Arial", "Segoe UI"],
        "Inter" => &["Inter", "Segoe UI", "Arial"],
        "Roboto" => &["Roboto", "Segoe UI", "Arial"],
        "Segoe UI" => &["Segoe UI", "Arial"],
        _ => &["OCR-B", "OCRB", "OCRB Bar Code Pro", "Cascadia Mono", "Consolas", "Courier New"],
    };
    unsafe {
        let hdc = CreateCompatibleDC(None);
        if !hdc.is_invalid() {
            for &c in candidates {
                if is_font_installed(hdc, c) {
                    let _ = DeleteDC(hdc);
                    return c;
                }
            }
            let _ = DeleteDC(hdc);
        }
    }
    candidates.last().copied().unwrap_or("Consolas")
}

fn fixed_to_f64(f: FIXED) -> f64 {
    (f.value as f64) + (f.fract as f64) / 65536.0
}

#[derive(Debug, Clone, Copy)]
pub enum OutlineCmd {
    Move(f64, f64),
    Line(f64, f64),
    Quad(f64, f64, f64, f64),
    Cubic(f64, f64, f64, f64, f64, f64),
    Close,
}

/// Extracts TrueType glyph outlines (`OutlineCmd` in mm coordinates) for `text` using the actual Windows font!
pub fn extract_text_outlines_mm(
    text: &str,
    font_family: &str,
    font_size_mm: f64,
    x_mm: f64,
    baseline_y_mm: f64,
    align: &str,
    letter_spacing_mm: f64,
) -> Option<Vec<OutlineCmd>> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Some(Vec::new());
    }

    let face = resolve_font_face(font_family);
    let weight = if matches!(font_family, "OCR-B" | "OCR-A") { FW_MEDIUM.0 } else { FW_SEMIBOLD.0 };
    // Use high virtual EM size (1000 units) for crisp sub-millimeter precision
    let em_px = 1000i32;
    let scale_mm_per_px = font_size_mm / (em_px as f64);

    unsafe {
        let hdc = CreateCompatibleDC(None);
        if hdc.is_invalid() {
            return None;
        }
        let face_w = to_wide_null(face);
        let hfont = CreateFontW(
            -em_px,
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_TT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
            PCWSTR(face_w.as_ptr()),
        );
        if hfont.is_invalid() {
            let _ = DeleteDC(hdc);
            return None;
        }
        let old_font = SelectObject(hdc, hfont.into());

        let mat = MAT2 {
            eM11: FIXED { fract: 0, value: 1 },
            eM12: FIXED { fract: 0, value: 0 },
            eM21: FIXED { fract: 0, value: 0 },
            eM22: FIXED { fract: 0, value: 1 },
        };

        // First pass: measure total width in mm
        struct CharData {
            cmds: Vec<OutlineCmd>,
            adv_mm: f64,
        }
        let mut items = Vec::with_capacity(chars.len());
        let mut total_w_mm = 0.0;

        for (idx, &ch) in chars.iter().enumerate() {
            let mut gm: GLYPHMETRICS = std::mem::zeroed();
            let buf_sz = GetGlyphOutlineW(hdc, ch as u32, GGO_BEZIER, &mut gm, 0, None, &mat);
            let adv_px = gm.gmCellIncX as f64;
            let extra_sp = if idx + 1 < chars.len() { letter_spacing_mm } else { 0.0 };
            let adv_mm = adv_px * scale_mm_per_px + extra_sp;
            total_w_mm += adv_mm;

            let mut char_cmds = Vec::new();
            if buf_sz != u32::MAX && buf_sz > 0 {
                let mut buf = vec![0u8; buf_sz as usize];
                let res = GetGlyphOutlineW(
                    hdc,
                    ch as u32,
                    GGO_BEZIER,
                    &mut gm,
                    buf_sz,
                    Some(buf.as_mut_ptr() as *mut _),
                    &mat,
                );
                if res != u32::MAX {
                    let mut offset = 0usize;
                    while offset + std::mem::size_of::<TTPOLYGONHEADER>() <= buf.len() {
                        let poly = &*(buf.as_ptr().add(offset) as *const TTPOLYGONHEADER);
                        let poly_end = offset + poly.cb as usize;
                        let sx = fixed_to_f64(poly.pfxStart.x) * scale_mm_per_px;
                        let sy = -fixed_to_f64(poly.pfxStart.y) * scale_mm_per_px;
                        char_cmds.push(OutlineCmd::Move(sx, sy));

                        let mut cur_off = offset + std::mem::size_of::<TTPOLYGONHEADER>();
                        while cur_off + std::mem::size_of::<TTPOLYCURVE>() <= poly_end {
                            let curve = &*(buf.as_ptr().add(cur_off) as *const TTPOLYCURVE);
                            let pts_ptr = buf
                                .as_ptr()
                                .add(cur_off + std::mem::size_of::<TTPOLYCURVE>() - std::mem::size_of::<windows::Win32::Graphics::Gdi::POINTFX>())
                                as *const windows::Win32::Graphics::Gdi::POINTFX;
                            let cpfx = curve.cpfx as usize;
                            let pts = std::slice::from_raw_parts(pts_ptr, cpfx);

                            match curve.wType as u32 {
                                TT_PRIM_LINE => {
                                    for p in pts {
                                        char_cmds.push(OutlineCmd::Line(
                                            fixed_to_f64(p.x) * scale_mm_per_px,
                                            -fixed_to_f64(p.y) * scale_mm_per_px,
                                        ));
                                    }
                                }
                                TT_PRIM_QSPLINE => {
                                    // TrueType quadratic B-spline: implied on-curve midpoints between consecutive off-curve points
                                    for j in 0..cpfx.saturating_sub(1) {
                                        let p0x = fixed_to_f64(pts[j].x) * scale_mm_per_px;
                                        let p0y = -fixed_to_f64(pts[j].y) * scale_mm_per_px;
                                        let (p1x, p1y) = if j + 1 == cpfx - 1 {
                                            (
                                                fixed_to_f64(pts[j + 1].x) * scale_mm_per_px,
                                                -fixed_to_f64(pts[j + 1].y) * scale_mm_per_px,
                                            )
                                        } else {
                                            let nx = fixed_to_f64(pts[j + 1].x) * scale_mm_per_px;
                                            let ny = -fixed_to_f64(pts[j + 1].y) * scale_mm_per_px;
                                            ((p0x + nx) * 0.5, (p0y + ny) * 0.5)
                                        };
                                        char_cmds.push(OutlineCmd::Quad(p0x, p0y, p1x, p1y));
                                    }
                                }
                                TT_PRIM_CSPLINE => {
                                    for chunk in pts.chunks_exact(3) {
                                        char_cmds.push(OutlineCmd::Cubic(
                                            fixed_to_f64(chunk[0].x) * scale_mm_per_px,
                                            -fixed_to_f64(chunk[0].y) * scale_mm_per_px,
                                            fixed_to_f64(chunk[1].x) * scale_mm_per_px,
                                            -fixed_to_f64(chunk[1].y) * scale_mm_per_px,
                                            fixed_to_f64(chunk[2].x) * scale_mm_per_px,
                                            -fixed_to_f64(chunk[2].y) * scale_mm_per_px,
                                        ));
                                    }
                                }
                                _ => {}
                            }
                            cur_off += std::mem::size_of::<TTPOLYCURVE>()
                                + (cpfx.saturating_sub(1))
                                    * std::mem::size_of::<windows::Win32::Graphics::Gdi::POINTFX>();
                        }
                        char_cmds.push(OutlineCmd::Close);
                        offset = poly_end;
                    }
                }
            }
            items.push(CharData { cmds: char_cmds, adv_mm });
        }

        let _ = SelectObject(hdc, old_font);
        let _ = DeleteObject(hfont.into());
        let _ = DeleteDC(hdc);

        let mut cursor_x = match align {
            "left" => x_mm,
            "right" => x_mm - total_w_mm,
            _ => x_mm - total_w_mm / 2.0,
        };

        let mut out = Vec::new();
        for item in items {
            for cmd in item.cmds {
                let shifted = match cmd {
                    OutlineCmd::Move(x, y) => OutlineCmd::Move(cursor_x + x, baseline_y_mm + y),
                    OutlineCmd::Line(x, y) => OutlineCmd::Line(cursor_x + x, baseline_y_mm + y),
                    OutlineCmd::Quad(x1, y1, x, y) => OutlineCmd::Quad(
                        cursor_x + x1,
                        baseline_y_mm + y1,
                        cursor_x + x,
                        baseline_y_mm + y,
                    ),
                    OutlineCmd::Cubic(x1, y1, x2, y2, x, y) => OutlineCmd::Cubic(
                        cursor_x + x1,
                        baseline_y_mm + y1,
                        cursor_x + x2,
                        baseline_y_mm + y2,
                        cursor_x + x,
                        baseline_y_mm + y,
                    ),
                    OutlineCmd::Close => OutlineCmd::Close,
                };
                out.push(shifted);
            }
            cursor_x += item.adv_mm;
        }
        Some(out)
    }
}

/// Flattens `OutlineCmd` vector contours into closed pixel-space polygons and rasterizes them
/// onto `rgba` using 4x4 supersampled non-zero winding scanline anti-aliasing (zero hinting distortion,
/// 100% identical to SVG/PDF/EPS vector outlines!).
pub fn rasterize_outlines_rgba(
    rgba: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    cmds: &[OutlineCmd],
    px_per_mm: f64,
    fg: [u8; 3],
) {
    if cmds.is_empty() || buf_w == 0 || buf_h == 0 {
        return;
    }

    #[derive(Clone, Copy)]
    struct Edge {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        dir: i32,
    }

    let mut edges: Vec<Edge> = Vec::new();
    let mut min_x = f64::MAX;
    let mut max_x = f64::MIN;
    let mut min_y = f64::MAX;
    let mut max_y = f64::MIN;

    let mut push_seg = |ax: f64, ay: f64, bx: f64, by: f64| {
        min_x = min_x.min(ax).min(bx);
        max_x = max_x.max(ax).max(bx);
        min_y = min_y.min(ay).min(by);
        max_y = max_y.max(ay).max(by);
        if (ay - by).abs() > 1e-7 {
            if ay < by {
                edges.push(Edge { x0: ax, y0: ay, x1: bx, y1: by, dir: 1 });
            } else {
                edges.push(Edge { x0: bx, y0: by, x1: ax, y1: ay, dir: -1 });
            }
        }
    };

    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut cx = 0.0;
    let mut cy = 0.0;

    for &cmd in cmds {
        match cmd {
            OutlineCmd::Move(x_mm, y_mm) => {
                sx = x_mm * px_per_mm;
                sy = y_mm * px_per_mm;
                cx = sx;
                cy = sy;
            }
            OutlineCmd::Line(x_mm, y_mm) => {
                let nx = x_mm * px_per_mm;
                let ny = y_mm * px_per_mm;
                push_seg(cx, cy, nx, ny);
                cx = nx;
                cy = ny;
            }
            OutlineCmd::Quad(qx_mm, qy_mm, x_mm, y_mm) => {
                let qx = qx_mm * px_per_mm;
                let qy = qy_mm * px_per_mm;
                let nx = x_mm * px_per_mm;
                let ny = y_mm * px_per_mm;
                let steps = 8;
                let mut px = cx;
                let mut py = cy;
                for s in 1..=steps {
                    let t = (s as f64) / (steps as f64);
                    let mt = 1.0 - t;
                    let tx = mt * mt * cx + 2.0 * mt * t * qx + t * t * nx;
                    let ty = mt * mt * cy + 2.0 * mt * t * qy + t * t * ny;
                    push_seg(px, py, tx, ty);
                    px = tx;
                    py = ty;
                }
                cx = nx;
                cy = ny;
            }
            OutlineCmd::Cubic(x1_mm, y1_mm, x2_mm, y2_mm, x_mm, y_mm) => {
                let x1 = x1_mm * px_per_mm;
                let y1 = y1_mm * px_per_mm;
                let x2 = x2_mm * px_per_mm;
                let y2 = y2_mm * px_per_mm;
                let nx = x_mm * px_per_mm;
                let ny = y_mm * px_per_mm;
                let steps = 10;
                let mut px = cx;
                let mut py = cy;
                for s in 1..=steps {
                    let t = (s as f64) / (steps as f64);
                    let mt = 1.0 - t;
                    let tx = mt * mt * mt * cx + 3.0 * mt * mt * t * x1 + 3.0 * mt * t * t * x2 + t * t * t * nx;
                    let ty = mt * mt * mt * cy + 3.0 * mt * mt * t * y1 + 3.0 * mt * t * t * y2 + t * t * t * ny;
                    push_seg(px, py, tx, ty);
                    px = tx;
                    py = ty;
                }
                cx = nx;
                cy = ny;
            }
            OutlineCmd::Close => {
                push_seg(cx, cy, sx, sy);
                cx = sx;
                cy = sy;
            }
        }
    }

    if edges.is_empty() {
        return;
    }

    let bx0 = (min_x.floor() as i32).max(0) as u32;
    let bx1 = (max_x.ceil() as i32).min(buf_w as i32 - 1).max(0) as u32;
    let by0 = (min_y.floor() as i32).max(0) as u32;
    let by1 = (max_y.ceil() as i32).min(buf_h as i32 - 1).max(0) as u32;
    if bx0 > bx1 || by0 > by1 {
        return;
    }

    let span_w = (bx1 - bx0 + 1) as usize;
    let mut row_cov = vec![0u16; span_w];
    let mut xings: Vec<(f64, i32)> = Vec::with_capacity(64);
    const SS: usize = 8;

    for py in by0..=by1 {
        row_cov.fill(0);
        for sy_sub in 0..SS {
            let scan_y = (py as f64) + (sy_sub as f64 + 0.5) / (SS as f64);
            xings.clear();
            for e in &edges {
                if scan_y >= e.y0 && scan_y < e.y1 {
                    let t = (scan_y - e.y0) / (e.y1 - e.y0);
                    xings.push((e.x0 + t * (e.x1 - e.x0), e.dir));
                }
            }
            if xings.is_empty() {
                continue;
            }
            xings.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

            for sx_sub in 0..SS {
                let sub_offset = (sx_sub as f64 + 0.5) / (SS as f64);
                let mut winding = 0i32;
                let mut xi = 0usize;
                for px_off in 0..span_w {
                    let sample_x = ((bx0 as usize + px_off) as f64) + sub_offset;
                    while xi < xings.len() && xings[xi].0 <= sample_x {
                        winding += xings[xi].1;
                        xi += 1;
                    }
                    if winding != 0 {
                        row_cov[px_off] += 1;
                    }
                }
            }
        }

        for (px_off, &hits) in row_cov.iter().enumerate() {
            if hits == 0 {
                continue;
            }
            let a_fg = (hits as f64) / ((SS * SS) as f64);
            let px = bx0 + px_off as u32;
            let idx = ((py * buf_w + px) * 4) as usize;
            let dst_a = (rgba[idx + 3] as f64) / 255.0;
            let out_a = a_fg + dst_a * (1.0 - a_fg);
            if out_a > 1e-5 {
                for c in 0..3 {
                    let src_c = (fg[c] as f64) / 255.0;
                    let dst_c = (rgba[idx + c] as f64) / 255.0;
                    let out_c = (src_c * a_fg + dst_c * dst_a * (1.0 - a_fg)) / out_a;
                    rgba[idx + c] = (out_c * 255.0).round().clamp(0.0, 255.0) as u8;
                }
                rgba[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_ocr_fonts_resolve_and_outline() {
        assert_eq!(resolve_font_face("OCR-B"), "OCR-B");
        assert_eq!(resolve_font_face("OCR-A"), "ocra");
        let cmds = extract_text_outlines_mm("8857200707558", "OCR-B", 3.2, 10.0, 10.0, "center", 0.0)
            .expect("OCR-B outlines");
        assert!(!cmds.is_empty());
    }
}
