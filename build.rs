use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Renders one supersampled RGBA square icon of `size x size`
fn render_icon_rgba(size: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let s = size as f64;
    let ss = 4; // 4x4 supersampling for razor-sharp anti-aliased edges

    // Normalized barcode bar intervals inside [0.22, 0.78]
    let bars: &[(f64, f64, bool)] = &[
        (0.215, 0.250, true),  // left guard 1
        (0.275, 0.305, true),  // left guard 2
        (0.345, 0.395, false), // bar
        (0.425, 0.455, false), // thin bar
        (0.485, 0.515, true),  // center guard
        (0.545, 0.605, false), // thick bar
        (0.635, 0.665, false), // thin bar
        (0.700, 0.730, true),  // right guard 1
        (0.755, 0.790, true),  // right guard 2
    ];

    let sd_round_rect = |px: f64, py: f64, cx: f64, cy: f64, hw: f64, hh: f64, r: f64| -> f64 {
        let qx = (px - cx).abs() - hw + r;
        let qy = (py - cy).abs() - hh + r;
        let out = (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - r;
        out
    };

    for y in 0..size {
        for x in 0..size {
            let mut r_acc = 0.0;
            let mut g_acc = 0.0;
            let mut b_acc = 0.0;
            let mut a_acc = 0.0;

            for sy in 0..ss {
                for sx in 0..ss {
                    let u = (x as f64 + (sx as f64 + 0.5) / ss as f64) / s;
                    let v = (y as f64 + (sy as f64 + 0.5) / ss as f64) / s;

                    // Outer rounded squircle badge
                    let d_outer = sd_round_rect(u, v, 0.5, 0.5, 0.455, 0.455, 0.21);
                    if d_outer > 0.0 {
                        continue;
                    }

                    // Smooth gradient: Sky #0EA5E9 (14,165,233) -> Ocean #0284C7 -> Deep #0369A1 (3,105,161)
                    let t = ((v - 0.04) / 0.92).clamp(0.0, 1.0);
                    let mut cr = 14.0 * (1.0 - t) + 2.0 * t;
                    let mut cg = 165.0 * (1.0 - t) + 98.0 * t;
                    let mut cb = 233.0 * (1.0 - t) + 161.0 * t;

                    // Subtle top-inner rim highlight
                    if d_outer > -0.022 && v < 0.35 {
                        cr = cr * 0.75 + 255.0 * 0.25;
                        cg = cg * 0.75 + 255.0 * 0.25;
                        cb = cb * 0.75 + 255.0 * 0.25;
                    }

                    // Inner white barcode card shadow
                    let d_shadow = sd_round_rect(u, v - 0.022, 0.5, 0.5, 0.355, 0.295, 0.085);
                    if d_shadow <= 0.0 {
                        cr *= 0.72;
                        cg *= 0.72;
                        cb *= 0.76;
                    }

                    // Inner crisp white barcode card
                    let d_card = sd_round_rect(u, v, 0.5, 0.5, 0.355, 0.295, 0.085);
                    if d_card <= 0.0 {
                        cr = 255.0;
                        cg = 255.0;
                        cb = 255.0;

                        // Barcode bars inside card
                        for &(x0, x1, is_guard) in bars {
                            let y_bot = if is_guard { 0.725 } else { 0.655 };
                            if u >= x0 && u <= x1 && v >= 0.275 && v <= y_bot {
                                cr = 15.0;
                                cg = 23.0;
                                cb = 42.0;
                                break;
                            }
                        }

                        // Small human-readable dots/pills under non-guard bars
                        if v >= 0.688 && v <= 0.725 {
                            if (u >= 0.345 && u <= 0.455) || (u >= 0.545 && u <= 0.665) {
                                cr = 2.0;
                                cg = 132.0;
                                cb = 199.0;
                            }
                        }
                    }

                    r_acc += cr;
                    g_acc += cg;
                    b_acc += cb;
                    a_acc += 255.0;
                }
            }

            let samples = (ss * ss) as f64;
            let idx = ((y * size + x) * 4) as usize;
            let alpha = (a_acc / samples).round().clamp(0.0, 255.0);
            if alpha > 0.0 {
                // Un-premultiply color by coverage so edge pixels don't darken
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

fn write_multi_size_ico(dest: &Path) {
    let sizes: &[u32] = &[16, 24, 32, 48, 64, 256];
    let frames: Vec<(u32, Vec<u8>)> = sizes
        .iter()
        .map(|&sz| {
            let rgba = render_icon_rgba(sz);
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

    let ico_path = manifest_dir.join("assets").join("app.ico");
    write_multi_size_ico(&ico_path);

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
