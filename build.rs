use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn parse_hex_rgb(s: &str, fallback: [u8; 3]) -> [u8; 3] {
    let h = s.trim().trim_start_matches('#');
    if h.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        ) {
            return [r, g, b];
        }
    }
    fallback
}

fn extract_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let pat = format!("{}=\"", name);
    let start = tag.find(&pat)? + pat.len();
    let end = tag[start..].find('"')?;
    Some(&tag[start..start + end])
}

/// Parses rect and M-h-v-h-z path primitives from assets/app.svg into `(x, y, w, h, rgb)`
fn parse_svg_rects(svg: &str) -> (f64, f64, f64, f64, Vec<(f64, f64, f64, f64, [u8; 3])>) {
    let mut vb_x = 0.0_f64;
    let mut vb_y = 0.0_f64;
    let mut vb_w = 24.0_f64;
    let mut vb_h = 24.0_f64;
    if let Some(vb) = extract_attr(svg, "viewBox") {
        let nums: Vec<f64> = vb.split_whitespace().filter_map(|s| s.parse().ok()).collect();
        if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            vb_x = nums[0];
            vb_y = nums[1];
            vb_w = nums[2];
            vb_h = nums[3];
        }
    }

    let mut rects = Vec::new();
    let mut pos = 0;
    while let Some(rel) = svg[pos..].find('<') {
        let start = pos + rel;
        let Some(end_rel) = svg[start..].find('>') else { break };
        let tag = &svg[start..start + end_rel + 1];
        pos = start + end_rel + 1;

        if tag.starts_with("<rect ") {
            let x = extract_attr(tag, "x").and_then(|v| v.parse().ok()).unwrap_or(0.0);
            let y = extract_attr(tag, "y").and_then(|v| v.parse().ok()).unwrap_or(0.0);
            let w = extract_attr(tag, "width").and_then(|v| v.parse().ok()).unwrap_or(0.0);
            let h = extract_attr(tag, "height").and_then(|v| v.parse().ok()).unwrap_or(0.0);
            let fill = extract_attr(tag, "fill").unwrap_or("#000000");
            if fill != "none" && w > 0.0 && h > 0.0 {
                rects.push((x, y, w, h, parse_hex_rgb(fill, [0, 0, 0])));
            }
        } else if tag.starts_with("<path ") {
            let fill = extract_attr(tag, "fill").unwrap_or("#000000");
            if fill == "none" {
                continue;
            }
            let rgb = parse_hex_rgb(fill, [0, 0, 0]);
            if let Some(d) = extract_attr(tag, "d") {
                for seg in d.split('M').skip(1) {
                    let s = seg.trim();
                    let Some(h_idx) = s.find('h') else { continue };
                    let xy: Vec<f64> = s[..h_idx]
                        .split(|c: char| c == ' ' || c == ',')
                        .filter(|p| !p.is_empty())
                        .filter_map(|p| p.parse().ok())
                        .collect();
                    let rest = &s[h_idx + 1..];
                    let Some(v_idx) = rest.find('v') else { continue };
                    let rw: f64 = match rest[..v_idx].trim().parse() {
                        Ok(v) => v,
                        Err(_) => continue,
                    };
                    let after_v = &rest[v_idx + 1..];
                    let end_v = after_v.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(after_v.len());
                    let rh: f64 = match after_v[..end_v].trim().parse() {
                        Ok(v) => v,
                        Err(_) => continue,
                    };
                    if xy.len() >= 2 && rw > 0.0 && rh > 0.0 {
                        rects.push((xy[0], xy[1], rw, rh, rgb));
                    }
                }
            }
        }
    }
    (vb_x, vb_y, vb_w, vb_h, rects)
}

/// Renders one supersampled RGBA square icon of `size x size` from `assets/app.svg`
fn render_icon_rgba_from_svg(size: u32, vb_x: f64, vb_y: f64, vb_w: f64, vb_h: f64, rects: &[(f64, f64, f64, f64, [u8; 3])]) -> Vec<u8> {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let s = size as f64;
    let ss = 4;

    for y in 0..size {
        for x in 0..size {
            let mut r_acc = 0.0;
            let mut g_acc = 0.0;
            let mut b_acc = 0.0;
            let mut a_acc = 0.0;

            for sy in 0..ss {
                for sx in 0..ss {
                    let u = vb_x + ((x as f64 + (sx as f64 + 0.5) / ss as f64) / s) * vb_w;
                    let v = vb_y + ((y as f64 + (sy as f64 + 0.5) / ss as f64) / s) * vb_h;

                    let mut hit: Option<[u8; 3]> = None;
                    for &(rx, ry, rw, rh, rgb) in rects {
                        if u >= rx && u <= rx + rw && v >= ry && v <= ry + rh {
                            hit = Some(rgb);
                        }
                    }
                    if let Some(rgb) = hit {
                        r_acc += rgb[0] as f64;
                        g_acc += rgb[1] as f64;
                        b_acc += rgb[2] as f64;
                        a_acc += 255.0;
                    }
                }
            }

            let samples = (ss * ss) as f64;
            let idx = ((y * size + x) * 4) as usize;
            let alpha = (a_acc / samples).round().clamp(0.0, 255.0);
            if alpha > 0.0 {
                let cov = a_acc / 255.0;
                rgba[idx] = (r_acc / cov).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = (g_acc / cov).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = (b_acc / cov).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 3] = alpha as u8;
            }
        }
    }
    rgba
}

/// Encodes one RGBA image as a 32-bpp BGRA Windows ICO DIB frame (bottom-up + AND bitmask)
fn rgba_to_ico_dib(size: u32, rgba: &[u8]) -> Vec<u8> {
    let and_row_bytes = (((size + 31) / 32) * 4) as usize;
    let xor_size = (size * size * 4) as usize;
    let and_size = and_row_bytes * (size as usize);
    let mut dib = Vec::with_capacity(40 + xor_size + and_size);

    // BITMAPINFOHEADER (40 bytes, height = size * 2 for XOR + AND)
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(size as i32).to_le_bytes());
    dib.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes()); // planes
    dib.extend_from_slice(&32u16.to_le_bytes()); // bpp
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&((xor_size + and_size) as u32).to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());

    // Bottom-up BGRA pixels
    for y in (0..size).rev() {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            dib.push(rgba[idx + 2]); // B
            dib.push(rgba[idx + 1]); // G
            dib.push(rgba[idx]);     // R
            dib.push(rgba[idx + 3]); // A
        }
    }

    // Bottom-up 1-bpp AND transparency mask
    for y in (0..size).rev() {
        let mut row = vec![0u8; and_row_bytes];
        for x in 0..size {
            let a = rgba[((y * size + x) * 4 + 3) as usize];
            if a == 0 {
                row[(x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
        dib.extend_from_slice(&row);
    }
    dib
}

fn write_multi_size_ico(svg_path: &Path, dest: &Path) {
    let svg = fs::read_to_string(svg_path).expect("Failed to read assets/app.svg");
    let (vb_x, vb_y, vb_w, vb_h, rects) = parse_svg_rects(&svg);
    let sizes: &[u32] = &[16, 24, 32, 48, 64, 256];
    let frames: Vec<(u32, Vec<u8>)> = sizes
        .iter()
        .map(|&sz| {
            let rgba = render_icon_rgba_from_svg(sz, vb_x, vb_y, vb_w, vb_h, &rects);
            (sz, rgba_to_ico_dib(sz, &rgba))
        })
        .collect();

    let count = frames.len() as u16;
    let mut ico = Vec::new();
    // ICONDIR header (6 bytes)
    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes()); // type 1 = ICO
    ico.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6u32 + (frames.len() as u32) * 16;
    for (sz, data) in &frames {
        let dim_byte = if *sz >= 256 { 0u8 } else { *sz as u8 };
        ico.push(dim_byte);
        ico.push(dim_byte);
        ico.push(0); // palette
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes());  // planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bpp
        ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in &frames {
        ico.extend_from_slice(data);
    }

    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(dest, ico).expect("Failed to write app.ico");
}

fn find_rc_exe() -> Option<PathBuf> {
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.join("x64").join("rc.exe").exists())
            .collect();
        versions.sort();
        if let Some(best) = versions.pop() {
            return Some(best.join("x64").join("rc.exe"));
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.svg");

    let build_date = Command::new("powershell")
        .args(["-NoProfile", "-Command", "Get-Date -Format yyyy-MM-dd"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "2026-12-18".to_string());
    println!("cargo:rustc-env=BACODE_BUILD_DATE={}", build_date);

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    let svg_path = manifest_dir.join("assets").join("app.svg");
    let ico_path = manifest_dir.join("assets").join("app.ico");
    write_multi_size_ico(&svg_path, &ico_path);

    let rc_path = out_dir.join("app.rc");
    let ico_escaped = ico_path.display().to_string().replace('\\', "\\\\");
    let rc_content = format!(
        r#"1 ICON "{}"
1 VERSIONINFO
FILEVERSION 1,1,0,0
PRODUCTVERSION 1,1,0,0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "Bacode Studio"
      VALUE "FileDescription", "Bacode Studio - Modern Barcode & 2D Code Generator"
      VALUE "FileVersion", "1.1.0"
      VALUE "InternalName", "bacode-studio"
      VALUE "OriginalFilename", "bacode-studio.exe"
      VALUE "ProductName", "Bacode Studio"
      VALUE "ProductVersion", "1.1.0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        ico_escaped
    );
    fs::write(&rc_path, rc_content).expect("Failed to write app.rc");

    let cvtres = Path::new(r"C:\Windows\Microsoft.NET\Framework64\v4.0.30319\cvtres.exe");
    if let (Some(rc_exe), true) = (find_rc_exe(), cvtres.exists()) {
        let res_path = out_dir.join("app.res");
        let obj_path = out_dir.join("app_res.o");

        let rc_ok = Command::new(rc_exe)
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg(&rc_path)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);

        if rc_ok {
            let cvt_ok = Command::new(cvtres)
                .arg("/NOLOGO")
                .arg("/MACHINE:X64")
                .arg(format!("/OUT:{}", obj_path.display()))
                .arg(&res_path)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);

            if cvt_ok && obj_path.exists() {
                println!("cargo:rustc-link-arg-bins={}", obj_path.display());
            }
        }
    }
}
