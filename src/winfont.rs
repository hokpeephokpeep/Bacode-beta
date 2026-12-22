use ab_glyph_rasterizer::{Point as RasPoint, Rasterizer};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::{Arc, Mutex, OnceLock};
use ttf_parser::{Face, OutlineBuilder};
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateFontW, DeleteDC, DeleteObject, GetFontData, GetTextFaceW,
    SelectObject, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DEFAULT_QUALITY,
    FF_DONTCARE, FW_NORMAL, GDI_ERROR, OUT_TT_PRECIS,
};

const OCRB_BYTES: &[u8] = include_bytes!("../assets/fonts/OCR-B.ttf");
const OCRA_BYTES: &[u8] = include_bytes!("../assets/fonts/ocra.ttf");

#[derive(Clone)]
struct CachedFont {
    face_name: &'static str,
    bytes: Arc<Vec<u8>>,
    face_index: u32,
}

static FONT_CACHE: OnceLock<Mutex<HashMap<String, CachedFont>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, CachedFont>> {
    FONT_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn candidates_for(family: &str) -> &'static [&'static str] {
    match family {
        "OCR-B" => &["OCRB", "OCR-B", "Arial", "Segoe UI"],
        "OCR-A" => &["ocra", "OCR-A", "OCR A Extended", "Arial", "Segoe UI"],
        "Cascadia Mono" => &["Cascadia Mono", "Cascadia Code", "Consolas", "Courier New"],
        "Cascadia Code" => &["Cascadia Code", "Cascadia Mono", "Consolas", "Courier New"],
        "Consolas" => &["Consolas", "Cascadia Mono", "Courier New"],
        "JetBrains Mono" => &["JetBrains Mono", "Fira Code", "Consolas", "Cascadia Mono", "Courier New"],
        "Fira Code" => &["Fira Code", "Cascadia Code", "Consolas", "Courier New"],
        "Source Code Pro" => &["Source Code Pro", "Consolas", "Courier New"],
        "Roboto Mono" => &["Roboto Mono", "Consolas", "Courier New"],
        "Ubuntu Mono" => &["Ubuntu Mono", "Consolas", "Courier New"],
        "Space Mono" => &["Space Mono", "Consolas", "Courier New"],
        "DejaVu Sans Mono" => &["DejaVu Sans Mono", "Consolas", "Courier New"],
        "IBM Plex Mono" => &["IBM Plex Mono", "Consolas", "Cascadia Mono"],
        "Courier New" => &["Courier New", "Consolas"],
        "Helvetica" => &["Helvetica", "Arial", "Segoe UI"],
        "Arial" => &["Arial", "Segoe UI"],
        "Inter" => &["Inter", "Segoe UI", "Arial"],
        "Roboto" => &["Roboto", "Segoe UI", "Arial"],
        "Segoe UI" => &["Segoe UI", "Arial"],
        "Google Sans" => &["Google Sans", "Inter", "Segoe UI", "Arial"],
        "Prompt" => &["Prompt", "Tahoma", "Segoe UI", "Arial"],
        "Kanit" => &["Kanit", "Prompt", "Tahoma", "Segoe UI", "Arial"],
        "Tahoma" => &["Tahoma", "Segoe UI", "Arial"],
        "IBM Plex Sans Thai" => &["IBM Plex Sans Thai", "Noto Sans Thai", "Tahoma", "Arial"],
        "Noto Sans Thai" => &["Noto Sans Thai", "Noto Sans Thai Medium", "Tahoma", "Arial"],
        "Sarabun" => &["Sarabun", "Tahoma", "Arial"],
        "Sukhumvit Set" => &["Sukhumvit Set", "Sukhumvit Set Text", "Tahoma", "Arial"],
        _ => &["OCRB", "Arial", "Segoe UI"],
    }
}

/// Reads exact native TrueType/OpenType font bytes from Windows GDI (`GetFontData`)
/// using `FW_NORMAL` so no synthetic bolding or hinting distortion is ever applied.
fn load_windows_font_bytes(face_name: &str) -> Option<(Vec<u8>, u32)> {
    unsafe {
        let hdc = CreateCompatibleDC(None);
        if hdc.is_invalid() {
            return None;
        }
        let wide = to_wide_null(face_name);
        let hfont = CreateFontW(
            -64,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_TT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            DEFAULT_QUALITY,
            DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
            PCWSTR(wide.as_ptr()),
        );
        if hfont.is_invalid() {
            let _ = DeleteDC(hdc);
            return None;
        }
        let old = SelectObject(hdc, hfont.into());

        // Verify Windows actually matched the requested face (avoid silent fallback to System/Arial)
        let mut actual_buf = [0u16; 128];
        let actual_len = GetTextFaceW(hdc, Some(&mut actual_buf)) as usize;
        let actual_name = if actual_len > 0 {
            let end = actual_buf[..actual_len]
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(actual_len);
            String::from_utf16_lossy(&actual_buf[..end])
        } else {
            String::new()
        };

        let mut result = None;
        if actual_name.eq_ignore_ascii_case(face_name) {
            let gdi_err = GDI_ERROR as u32;
            // Try TTC ('ttcf') table first for TrueType Collections, then raw single font (table = 0)
            let ttcf_tag = u32::from_le_bytes(*b"ttcf");
            let ttc_size = GetFontData(hdc, ttcf_tag, 0, None, 0);
            if ttc_size != gdi_err && ttc_size > 12 {
                let mut buf = vec![0u8; ttc_size as usize];
                if GetFontData(hdc, ttcf_tag, 0, Some(buf.as_mut_ptr() as *mut _), ttc_size)
                    != gdi_err
                {
                    if let Some(idx) = find_face_index_in_ttc(&buf, face_name) {
                        result = Some((buf, idx));
                    }
                }
            }
            if result.is_none() {
                let size = GetFontData(hdc, 0, 0, None, 0);
                if size != gdi_err && size > 12 {
                    let mut buf = vec![0u8; size as usize];
                    if GetFontData(hdc, 0, 0, Some(buf.as_mut_ptr() as *mut _), size) != gdi_err
                        && Face::parse(&buf, 0).is_ok()
                    {
                        result = Some((buf, 0));
                    }
                }
            }
        }

        let _ = SelectObject(hdc, old);
        let _ = DeleteObject(hfont.into());
        let _ = DeleteDC(hdc);
        result
    }
}

fn find_face_index_in_ttc(data: &[u8], target_name: &str) -> Option<u32> {
    let count = ttf_parser::fonts_in_collection(data).unwrap_or(1);
    for idx in 0..count {
        if let Ok(face) = Face::parse(data, idx) {
            for name in face.names() {
                if let Some(s) = name.to_string() {
                    if s.eq_ignore_ascii_case(target_name) {
                        return Some(idx);
                    }
                }
            }
        }
    }
    if Face::parse(data, 0).is_ok() {
        Some(0)
    } else {
        None
    }
}

fn bundled_font_file(family: &str, bold: bool) -> Option<&'static str> {
    if bold {
        match family {
            "Arial" | "Helvetica" => return Some("ArialBold.ttf"),
            "Google Sans" => return Some("GoogleSansBold.ttf"),
            "Prompt" => return Some("PromptBold.ttf"),
            "Kanit" => return Some("KanitBold.ttf"),
            "Tahoma" => return Some("TahomaBold.ttf"),
            "IBM Plex Sans Thai" => return Some("IBMPlexSansThaiBold.ttf"),
            "Noto Sans Thai" => return Some("NotoSansThaiBold.ttf"),
            "Sarabun" => return Some("SarabunBold.ttf"),
            "Sukhumvit Set" => return Some("SukhumvitSetBold.ttf"),
            _ => {}
        }
    }
    match family {
        "OCR-B" => Some("OCR-B.ttf"),
        "OCR-A" => Some("ocra.ttf"),
        "Arial" => Some("Arial.ttf"),
        "Helvetica" => Some("Helvetica.ttf"),
        "Cascadia Mono" => Some("CascadiaMono.ttf"),
        "Cascadia Code" => Some("CascadiaCode.ttf"),
        "Consolas" => Some("Consolas.ttf"),
        "JetBrains Mono" => Some("JetBrainsMono.ttf"),
        "Fira Code" => Some("FiraCode.ttf"),
        "Source Code Pro" => Some("SourceCodePro.ttf"),
        "Roboto Mono" => Some("RobotoMono.ttf"),
        "Ubuntu Mono" => Some("UbuntuMono.ttf"),
        "Space Mono" => Some("SpaceMono.ttf"),
        "DejaVu Sans Mono" => Some("DejaVuSansMono.ttf"),
        "IBM Plex Mono" => Some("IBMPlexMono.ttf"),
        "Courier New" => Some("CourierNew.ttf"),
        "Inter" => Some("Inter.ttf"),
        "Roboto" => Some("Roboto.ttf"),
        "Segoe UI" => Some("SegoeUI.ttf"),
        "Google Sans" => Some("GoogleSans.ttf"),
        "Prompt" => Some("Prompt.ttf"),
        "Kanit" => Some("Kanit.ttf"),
        "Tahoma" => Some("Tahoma.ttf"),
        "IBM Plex Sans Thai" => Some("IBMPlexSansThai.ttf"),
        "Noto Sans Thai" => Some("NotoSansThai.ttf"),
        "Sarabun" => Some("Sarabun.ttf"),
        "Sukhumvit Set" => Some("SukhumvitSet.ttf"),
        _ => None,
    }
}

fn load_bundled_disk_font(file_name: &str) -> Option<Vec<u8>> {
    let mut paths = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(p) = exe.parent() {
            paths.push(p.join("assets").join("fonts").join(file_name));
        }
    }
    paths.push(std::path::PathBuf::from("assets/fonts").join(file_name));
    for path in paths {
        if let Ok(bytes) = std::fs::read(&path) {
            if Face::parse(&bytes, 0).is_ok() {
                return Some(bytes);
            }
        }
    }
    None
}

fn load_font_for_family(family: &str, bold: bool) -> CachedFont {
    let cache_key = if bold {
        format!("{}:bold", family)
    } else {
        family.to_string()
    };
    if let Ok(guard) = cache().lock() {
        if let Some(hit) = guard.get(&cache_key) {
            return hit.clone();
        }
    }

    let resolved = (|| -> CachedFont {
        if let Some(file_name) = bundled_font_file(family, bold) {
            if let Some(bytes) = load_bundled_disk_font(file_name) {
                let face_name = match family {
                    "OCR-B" => "OCRB",
                    "OCR-A" => "ocra",
                    _ => candidates_for(family).first().copied().unwrap_or("Arial"),
                };
                return CachedFont {
                    face_name,
                    bytes: Arc::new(bytes),
                    face_index: 0,
                };
            }
        }
        for &cand in candidates_for(family) {
            if cand == "OCRB" {
                return CachedFont {
                    face_name: "OCRB",
                    bytes: Arc::new(OCRB_BYTES.to_vec()),
                    face_index: 0,
                };
            }
            if cand == "ocra" {
                return CachedFont {
                    face_name: "ocra",
                    bytes: Arc::new(OCRA_BYTES.to_vec()),
                    face_index: 0,
                };
            }
            if let Some((bytes, idx)) = load_windows_font_bytes(cand) {
                return CachedFont {
                    face_name: cand,
                    bytes: Arc::new(bytes),
                    face_index: idx,
                };
            }
        }
        CachedFont {
            face_name: "OCRB",
            bytes: Arc::new(OCRB_BYTES.to_vec()),
            face_index: 0,
        }
    })();

    if let Ok(mut guard) = cache().lock() {
        guard.insert(cache_key, resolved.clone());
    }
    resolved
}

pub fn resolve_font_face(family: &str) -> &'static str {
    load_font_for_family(family, false).face_name
}

#[derive(Debug, Clone, Copy)]
pub enum OutlineCmd {
    Move(f64, f64),
    Line(f64, f64),
    Quad(f64, f64, f64, f64),
    Cubic(f64, f64, f64, f64, f64, f64),
    Close,
}

struct MmOutlineCollector {
    cmds: Vec<OutlineCmd>,
    offset_x: f64,
    baseline_y: f64,
    scale: f64,
}

impl OutlineBuilder for MmOutlineCollector {
    fn move_to(&mut self, x: f32, y: f32) {
        self.cmds.push(OutlineCmd::Move(
            self.offset_x + (x as f64) * self.scale,
            self.baseline_y - (y as f64) * self.scale,
        ));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.cmds.push(OutlineCmd::Line(
            self.offset_x + (x as f64) * self.scale,
            self.baseline_y - (y as f64) * self.scale,
        ));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.cmds.push(OutlineCmd::Quad(
            self.offset_x + (x1 as f64) * self.scale,
            self.baseline_y - (y1 as f64) * self.scale,
            self.offset_x + (x as f64) * self.scale,
            self.baseline_y - (y as f64) * self.scale,
        ));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.cmds.push(OutlineCmd::Cubic(
            self.offset_x + (x1 as f64) * self.scale,
            self.baseline_y - (y1 as f64) * self.scale,
            self.offset_x + (x2 as f64) * self.scale,
            self.baseline_y - (y2 as f64) * self.scale,
            self.offset_x + (x as f64) * self.scale,
            self.baseline_y - (y as f64) * self.scale,
        ));
    }

    fn close(&mut self) {
        self.cmds.push(OutlineCmd::Close);
    }
}

fn native_cap_height_units(face: &Face<'_>) -> f64 {
    for ch in ['0', 'H'] {
        if let Some(gid) = face.glyph_index(ch) {
            if let Some(bb) = face.glyph_bounding_box(gid) {
                let h = (bb.y_max as f64) - (bb.y_min as f64);
                if h > 10.0 {
                    return h;
                }
            }
        }
    }
    if let Some(cap) = face.capital_height() {
        if cap > 10 {
            return cap as f64;
        }
    }
    (face.units_per_em() as f64) * 0.72
}

fn native_kerning_units(face: &Face<'_>, left: ttf_parser::GlyphId, right: ttf_parser::GlyphId) -> f64 {
    if let Some(kern) = face.tables().kern {
        for subtable in kern.subtables {
            if subtable.horizontal && !subtable.variable {
                if let Some(k) = subtable.glyphs_kerning(left, right) {
                    return k as f64;
                }
            }
        }
    }
    0.0
}

/// Extracts exact native TrueType/OpenType glyph outlines (`OutlineCmd` in mm coordinates)
/// directly via `ttf-parser` with 1:1 native proportions, zero GDI hinting distortion,
/// and standardized cap-height alignment.
pub fn extract_text_outlines_mm(
    text: &str,
    font_family: &str,
    font_size_mm: f64,
    x_mm: f64,
    baseline_y_mm: f64,
    align: &str,
    letter_spacing_mm: f64,
) -> Option<Vec<OutlineCmd>> {
    extract_text_outlines_mm_styled(
        text,
        font_family,
        font_size_mm,
        x_mm,
        baseline_y_mm,
        align,
        letter_spacing_mm,
        false,
    )
}

pub fn extract_text_outlines_mm_styled(
    text: &str,
    font_family: &str,
    font_size_mm: f64,
    x_mm: f64,
    baseline_y_mm: f64,
    align: &str,
    letter_spacing_mm: f64,
    bold: bool,
) -> Option<Vec<OutlineCmd>> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Some(Vec::new());
    }

    let font = load_font_for_family(font_family, bold);
    let face = Face::parse(&font.bytes, font.face_index).ok()?;

    // Uniform 1:1 scaling so character cap-height matches standard GS1/ISO HRI height
    // (~0.88 * font_size_mm, e.g. ~2.42mm at 2.75mm nominal) without distorting the typeface.
    let cap_units = native_cap_height_units(&face);
    let scale = (font_size_mm * 0.88) / cap_units;

    let mut glyphs = Vec::with_capacity(chars.len());
    let mut total_w_mm = 0.0;
    let mut prev_gid: Option<ttf_parser::GlyphId> = None;

    for (idx, &ch) in chars.iter().enumerate() {
        let gid = face.glyph_index(ch).or_else(|| face.glyph_index(' '));
        let kern_mm = match (prev_gid, gid) {
            (Some(l), Some(r)) => native_kerning_units(&face, l, r) * scale,
            _ => 0.0,
        };
        let adv_units = gid
            .and_then(|g| face.glyph_hor_advance(g))
            .map(|a| a as f64)
            .unwrap_or((face.units_per_em() as f64) * 0.5);
        let extra_sp = if idx + 1 < chars.len() { letter_spacing_mm } else { 0.0 };
        let step_mm = adv_units * scale + extra_sp;
        total_w_mm += kern_mm + step_mm;
        glyphs.push((gid, kern_mm, step_mm));
        prev_gid = gid;
    }

    let mut cursor_x = match align {
        "left" => x_mm,
        "right" => x_mm - total_w_mm,
        _ => x_mm - total_w_mm * 0.5,
    };

    let mut collector = MmOutlineCollector {
        cmds: Vec::with_capacity(chars.len() * 24),
        offset_x: cursor_x,
        baseline_y: baseline_y_mm,
        scale,
    };

    for (gid, kern_mm, step_mm) in glyphs {
        cursor_x += kern_mm;
        collector.offset_x = cursor_x;
        if let Some(g) = gid {
            let _ = face.outline_glyph(g, &mut collector);
        }
        cursor_x += step_mm;
    }

    Some(collector.cmds)
}

/// Rasterizes exact `OutlineCmd` vector contours onto `rgba` using `ab_glyph_rasterizer`'s
/// analytical area-coverage algorithm (crisp sub-pixel anti-aliasing, zero blur/jaggies,
/// exact hole/winding preservation).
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

    let mut min_x = f64::MAX;
    let mut max_x = f64::MIN;
    let mut min_y = f64::MAX;
    let mut max_y = f64::MIN;

    let mut expand = |x: f64, y: f64| {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    };

    for &cmd in cmds {
        match cmd {
            OutlineCmd::Move(x, y) | OutlineCmd::Line(x, y) => {
                expand(x * px_per_mm, y * px_per_mm);
            }
            OutlineCmd::Quad(x1, y1, x, y) => {
                expand(x1 * px_per_mm, y1 * px_per_mm);
                expand(x * px_per_mm, y * px_per_mm);
            }
            OutlineCmd::Cubic(x1, y1, x2, y2, x, y) => {
                expand(x1 * px_per_mm, y1 * px_per_mm);
                expand(x2 * px_per_mm, y2 * px_per_mm);
                expand(x * px_per_mm, y * px_per_mm);
            }
            OutlineCmd::Close => {}
        }
    }

    if min_x > max_x || min_y > max_y {
        return;
    }

    let bx0 = (min_x.floor() as i32 - 1).max(0) as u32;
    let by0 = (min_y.floor() as i32 - 1).max(0) as u32;
    let bx1 = (max_x.ceil() as i32 + 1).min(buf_w as i32 - 1).max(0) as u32;
    let by1 = (max_y.ceil() as i32 + 1).min(buf_h as i32 - 1).max(0) as u32;
    if bx0 > bx1 || by0 > by1 {
        return;
    }

    let rw = (bx1 - bx0 + 1) as usize;
    let rh = (by1 - by0 + 1) as usize;
    let ox = bx0 as f64;
    let oy = by0 as f64;

    let mut ras = Rasterizer::new(rw, rh);
    let to_pt = |x_mm: f64, y_mm: f64| -> RasPoint {
        RasPoint {
            x: (x_mm * px_per_mm - ox) as f32,
            y: (y_mm * px_per_mm - oy) as f32,
        }
    };

    let mut start = RasPoint { x: 0.0, y: 0.0 };
    let mut cur = start;
    let mut has_start = false;

    for &cmd in cmds {
        match cmd {
            OutlineCmd::Move(x, y) => {
                start = to_pt(x, y);
                cur = start;
                has_start = true;
            }
            OutlineCmd::Line(x, y) => {
                let p = to_pt(x, y);
                ras.draw_line(cur, p);
                cur = p;
            }
            OutlineCmd::Quad(x1, y1, x, y) => {
                let c = to_pt(x1, y1);
                let p = to_pt(x, y);
                ras.draw_quad(cur, c, p);
                cur = p;
            }
            OutlineCmd::Cubic(x1, y1, x2, y2, x, y) => {
                let c1 = to_pt(x1, y1);
                let c2 = to_pt(x2, y2);
                let p = to_pt(x, y);
                ras.draw_cubic(cur, c1, c2, p);
                cur = p;
            }
            OutlineCmd::Close => {
                if has_start && ((cur.x - start.x).abs() > 1e-5 || (cur.y - start.y).abs() > 1e-5) {
                    ras.draw_line(cur, start);
                }
                cur = start;
                has_start = false;
            }
        }
    }

    ras.for_each_pixel_2d(|lx, ly, cov| {
        let a_fg = (cov as f64).clamp(0.0, 1.0);
        if a_fg <= 1e-4 {
            return;
        }
        let px = bx0 + lx;
        let py = by0 + ly;
        if px >= buf_w || py >= buf_h {
            return;
        }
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
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_ocr_fonts_resolve_and_outline() {
        assert_eq!(resolve_font_face("OCR-B"), "OCRB");
        assert_eq!(resolve_font_face("OCR-A"), "ocra");

        for sample in ["0123456789", "8857200707558"] {
            let cmds = extract_text_outlines_mm(sample, "OCR-B", 2.75, 10.0, 10.0, "center", 0.0)
                .expect("OCR-B outlines");
            let moves = cmds.iter().filter(|c| matches!(c, OutlineCmd::Move(_, _))).count();
            let closes = cmds.iter().filter(|c| matches!(c, OutlineCmd::Close)).count();
            let curves = cmds
                .iter()
                .filter(|c| matches!(c, OutlineCmd::Quad(_, _, _, _) | OutlineCmd::Cubic(_, _, _, _, _, _)))
                .count();
            assert!(moves > sample.len(), "expected multi-contour glyphs with holes for {}", sample);
            assert_eq!(moves, closes, "every contour must be closed for {}", sample);
            assert!(curves > 40, "expected smooth curved outlines for OCR-B {}", sample);
        }
    }

    #[test]
    fn ocrb_preserves_holes_and_consistent_cap_height() {
        for (ch, min_contours) in [('0', 2usize), ('6', 2), ('8', 3), ('9', 2)] {
            let s = ch.to_string();
            let cmds = extract_text_outlines_mm(&s, "OCR-B", 3.0, 5.0, 5.0, "center", 0.0)
                .expect("glyph outline");
            let contours = cmds.iter().filter(|c| matches!(c, OutlineCmd::Move(_, _))).count();
            assert!(
                contours >= min_contours,
                "OCR-B '{}' should have >= {} contours (outer + hole), got {}",
                ch,
                min_contours,
                contours
            );
        }

        let cmds0 = extract_text_outlines_mm("0", "OCR-B", 4.0, 5.0, 6.0, "center", 0.0)
            .expect("OCR-B '0' outline");
        let (mut minx, mut maxx, mut miny, mut maxy) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for c in &cmds0 {
            match *c {
                OutlineCmd::Move(x, y)
                | OutlineCmd::Line(x, y)
                | OutlineCmd::Quad(_, _, x, y)
                | OutlineCmd::Cubic(_, _, _, _, x, y) => {
                    minx = minx.min(x);
                    maxx = maxx.max(x);
                    miny = miny.min(y);
                    maxy = maxy.max(y);
                }
                OutlineCmd::Close => {}
            }
        }
        let px_per_mm = 20.0;
        let w = 200u32;
        let h = 200u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        rasterize_outlines_rgba(&mut rgba, w, h, &cmds0, px_per_mm, [0, 0, 0]);
        let cx = (((minx + maxx) * 0.5) * px_per_mm).round() as u32;
        let cy = (((miny + maxy) * 0.5) * px_per_mm).round() as u32;
        let center_alpha = rgba[((cy * w + cx) * 4 + 3) as usize];
        assert_eq!(center_alpha, 0, "interior hole of OCR-B '0' must remain transparent");

        let has_opaque_stroke = rgba.chunks_exact(4).any(|px| px[3] > 200);
        assert!(has_opaque_stroke, "OCR-B '0' ring must render opaque pixels");

        let measure_h = |fam: &str| -> f64 {
            let cmds = extract_text_outlines_mm("8857200707558", fam, 2.75, 10.0, 10.0, "center", 0.0)
                .unwrap();
            let (mut lo, mut hi) = (f64::MAX, f64::MIN);
            for c in &cmds {
                match *c {
                    OutlineCmd::Move(_, y)
                    | OutlineCmd::Line(_, y)
                    | OutlineCmd::Quad(_, _, _, y)
                    | OutlineCmd::Cubic(_, _, _, _, _, y) => {
                        lo = lo.min(y);
                        hi = hi.max(y);
                    }
                    OutlineCmd::Close => {}
                }
            }
            hi - lo
        };
        let h_ocrb = measure_h("OCR-B");
        let h_ocra = measure_h("OCR-A");
        let h_arial = measure_h("Arial");
        assert!(
            (h_ocrb - h_ocra).abs() < 0.20 && (h_ocrb - h_arial).abs() < 0.20,
            "cap heights should align cleanly: OCR-B={:.3}mm, OCR-A={:.3}mm, Arial={:.3}mm",
            h_ocrb,
            h_ocra,
            h_arial
        );
    }

    #[test]
    fn all_font_list_entries_load_from_assets_and_outline() {
        let all_fonts = [
            "OCR-B", "OCR-A", "Arial", "Helvetica", "Cascadia Mono", "Cascadia Code",
            "Consolas", "JetBrains Mono", "Fira Code", "Source Code Pro", "Roboto Mono",
            "Ubuntu Mono", "Space Mono", "DejaVu Sans Mono", "IBM Plex Mono",
            "Courier New", "Inter", "Roboto", "Segoe UI", "Google Sans",
            "Prompt", "Kanit", "Tahoma", "IBM Plex Sans Thai",
            "Noto Sans Thai", "Sarabun", "Sukhumvit Set",
        ];
        for fam in all_fonts {
            let file = bundled_font_file(fam, false).expect("mapped bundled font file");
            assert!(
                load_bundled_disk_font(file).is_some(),
                "missing or unreadable assets/fonts/{} for {}",
                file,
                fam
            );
            let cmds = extract_text_outlines_mm("0123456789", fam, 2.75, 10.0, 10.0, "center", 0.0)
                .expect("outline generation");
            assert!(!cmds.is_empty(), "empty outlines for {}", fam);
        }
        for bold_fam in ["Prompt", "Kanit", "Tahoma", "Arial"] {
            let cmds = extract_text_outlines_mm_styled("50.-", bold_fam, 2.5, 10.0, 10.0, "center", 0.0, true)
                .expect("bold outline");
            assert!(!cmds.is_empty());
        }
    }
}
