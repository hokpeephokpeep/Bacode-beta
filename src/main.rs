#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audit;
mod drag;
mod encoders;
mod lookup;
mod models;
mod render;
mod screen_reader;
mod winfont;

use models::{all_symbologies, BarcodeConfig, RenderResponse, SavedPreset};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Icon, WindowBuilder};
use wry::http::{Request, Response, StatusCode};
use wry::WebViewBuilder;

#[derive(Debug, Clone)]
enum UserEvent {
    StartDrag(PathBuf),
    ContextRead,
    ContextCreate(Option<String>),
    NativeReadResult(Result<Option<(String, String)>, String>),
    NativeCreateResult { data: String, matches: Vec<serde_json::Value> },
    MinimizeWindow,
    FocusWindow,
    QuitApp,
}

fn find_compatible_symbologies(raw_data: &str) -> Vec<serde_json::Value> {
    let text = raw_data.trim();
    if text.is_empty() {
        return Vec::new();
    }

    let syms = all_symbologies();
    let mut results: Vec<(i32, serde_json::Value)> = Vec::new();
    let is_url = text.starts_with("http://") || text.starts_with("https://") || text.starts_with("www.");
    let is_digits = text.chars().all(|c| c.is_ascii_digit());

    if text.starts_with("WIFI:") {
        if let Some(m) = syms.iter().find(|s| s.id == "wifi-qr") {
            let mut c = BarcodeConfig::default();
            c.symbology = "qr-code".into();
            c.data = text.to_string();
            let svg = encoders::build_geometry(&c)
                .map(|g| render::render_svg(&g, &c))
                .unwrap_or_default();
            results.push((0, serde_json::json!({
                "id": m.id, "name": m.name, "category": m.category, "svg": svg
            })));
        }
    }
    if text.starts_with("BEGIN:VCARD") {
        if let Some(m) = syms.iter().find(|s| s.id == "qr-vcard") {
            let mut c = BarcodeConfig::default();
            c.symbology = "qr-code".into();
            c.data = text.to_string();
            let svg = encoders::build_geometry(&c)
                .map(|g| render::render_svg(&g, &c))
                .unwrap_or_default();
            results.push((0, serde_json::json!({
                "id": m.id, "name": m.name, "category": m.category, "svg": svg
            })));
        }
    }

    for s in &syms {
        if matches!(s.id.as_str(), "wifi-qr" | "qr-vcard" | "epc-qr") {
            continue;
        }
        let mut c = BarcodeConfig::default();
        c.symbology = s.id.clone();
        c.data = text.to_string();
        if let Ok(geom) = encoders::build_geometry(&c) {
            let svg = render::render_svg(&geom, &c);
            let rank = match s.id.as_str() {
                "ean-13" | "isbn-13" | "ean-8" | "upc-a" | "upc-e" | "itf-14" if is_digits => 1,
                "qr-code" if is_url => 1,
                "qr-code" => 2,
                "micro-qr" => 3,
                "data-matrix" => 4,
                "aztec" => 5,
                "pdf-417" => 6,
                "code-128" => 7,
                _ => 20,
            };
            results.push((rank, serde_json::json!({
                "id": s.id,
                "name": s.name,
                "category": s.category,
                "svg": svg
            })));
        }
    }

    results.sort_by_key(|(r, _)| *r);
    results.into_iter().map(|(_, v)| v).collect()
}

fn prepare_custom_logo(path: &std::path::Path) -> Result<String, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "svg" | "png" | "jpg" | "jpeg" => Ok(path.display().to_string()),
        "ai" | "eps" => {
            use std::collections::hash_map::DefaultHasher;
            use std::hash::{Hash, Hasher};
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;

            let cache_dir = std::env::temp_dir().join("bacode-studio-logos");
            let _ = fs::create_dir_all(&cache_dir);
            let mut hasher = DefaultHasher::new();
            path.hash(&mut hasher);
            if let Ok(meta) = fs::metadata(path) {
                if let Ok(mtime) = meta.modified() {
                    mtime.hash(&mut hasher);
                }
            }
            let key = format!("{:016x}", hasher.finish());
            let out_svg = cache_dir.join(format!("{}.svg", key));
            let out_png = cache_dir.join(format!("{}.png", key));
            if out_svg.exists() {
                return Ok(out_svg.display().to_string());
            }
            if out_png.exists() {
                return Ok(out_png.display().to_string());
            }

            // 1. Try Inkscape CLI
            let inkscape_candidates = [
                "inkscape",
                r"C:\Program Files\Inkscape\bin\inkscape.exe",
            ];
            for bin in &inkscape_candidates {
                if let Ok(st) = std::process::Command::new(bin)
                    .arg(path)
                    .arg("--export-plain-svg")
                    .arg(format!("--export-filename={}", out_svg.display()))
                    .creation_flags(CREATE_NO_WINDOW)
                    .status()
                {
                    if st.success() && out_svg.exists() {
                        return Ok(out_svg.display().to_string());
                    }
                }
            }

            // 2. Try Ghostscript CLI
            let gs_candidates = ["gswin64c", "gswin32c", "gs"];
            for bin in &gs_candidates {
                if let Ok(st) = std::process::Command::new(bin)
                    .args([
                        "-dSAFER",
                        "-dBATCH",
                        "-dNOPAUSE",
                        "-dEPSCrop",
                        "-sDEVICE=pngalpha",
                        "-r300",
                    ])
                    .arg(format!("-sOutputFile={}", out_png.display()))
                    .arg(path)
                    .creation_flags(CREATE_NO_WINDOW)
                    .status()
                {
                    if st.success() && out_png.exists() {
                        return Ok(out_png.display().to_string());
                    }
                }
            }

            // 3. For PDF-compatible .ai files, try Windows.Data.Pdf via PowerShell
            let is_pdf_header = fs::read(path)
                .map(|b| b.starts_with(b"%PDF-"))
                .unwrap_or(false);
            if is_pdf_header {
                let ps_script = r#"
param([string]$src, [string]$dst)
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Data.Pdf.PdfDocument, Windows.Data.Pdf, ContentType=WindowsRuntime]
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime]
$null = [Windows.Storage.Streams.InMemoryRandomAccessStream, Windows.Storage.Streams, ContentType=WindowsRuntime]
$asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
function Await($op, $t) { $m = $asTaskGeneric.MakeGenericMethod($t); $t2 = $m.Invoke($null, @($op)); $t2.Wait(); return $t2.Result }
$file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($src)) ([Windows.Storage.StorageFile])
$pdf = Await ([Windows.Data.Pdf.PdfDocument]::LoadFromFileAsync($file)) ([Windows.Data.Pdf.PdfDocument])
$page = $pdf.GetPage(0)
$stream = New-Object Windows.Storage.Streams.InMemoryRandomAccessStream
$opts = New-Object Windows.Data.Pdf.PdfPageRenderOptions
$opts.DestinationWidth = 512
$t = $page.RenderToStreamAsync($stream, $opts).AsTask()
$t.Wait()
$reader = New-Object System.IO.BinaryReader([System.IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($stream))
$stream.Seek(0)
$bytes = $reader.ReadBytes([int]$stream.Size)
[System.IO.File]::WriteAllBytes($dst, $bytes)
"#;
                if let Ok(st) = std::process::Command::new("powershell")
                    .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", ps_script])
                    .arg(path)
                    .arg(&out_png)
                    .creation_flags(CREATE_NO_WINDOW)
                    .status()
                {
                    if st.success() && out_png.exists() {
                        return Ok(out_png.display().to_string());
                    }
                }
            }

            Err("Unable to convert .ai/.eps file. Install Inkscape or Ghostscript, or export as SVG/PNG.".into())
        }
        _ => Err(format!("Unsupported logo format: .{}", ext)),
    }
}

fn find_git_repo_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(p) = exe.parent() {
            candidates.push(p.to_path_buf());
            if let Some(gp) = p.parent() {
                candidates.push(gp.to_path_buf());
            }
        }
    }
    for dir in candidates {
        if dir.join(".git").exists() && dir.join("Cargo.toml").exists() {
            return Some(dir);
        }
    }
    None
}

fn run_git_hidden(repo_dir: &std::path::Path, args: &[&str]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo_dir)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run git: {}", e))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("git {:?} failed", args)
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn check_git_update() -> Result<serde_json::Value, String> {
    let repo_dir = find_git_repo_dir().ok_or_else(|| "Git repository not found".to_string())?;
    run_git_hidden(&repo_dir, &["fetch", "origin", "main"])?;
    let local_hash = run_git_hidden(&repo_dir, &["rev-parse", "--short", "HEAD"])?;
    let remote_hash = run_git_hidden(&repo_dir, &["rev-parse", "--short", "origin/main"])?;
    let behind_str = run_git_hidden(&repo_dir, &["rev-list", "--count", "HEAD..origin/main"])?;
    let behind_count: usize = behind_str.parse().unwrap_or(0);
    let latest_message = run_git_hidden(&repo_dir, &["log", "-1", "--format=%h %s", "origin/main"])
        .unwrap_or_default();
    Ok(serde_json::json!({
        "ok": true,
        "hasUpdate": behind_count > 0,
        "behindCount": behind_count,
        "localHash": local_hash,
        "remoteHash": remote_hash,
        "latestMessage": latest_message,
        "repoDir": repo_dir.display().to_string()
    }))
}

fn apply_git_update_and_rebuild() -> Result<String, String> {
    let repo_dir = find_git_repo_dir().ok_or_else(|| "Git repository not found".to_string())?;
    run_git_hidden(&repo_dir, &["pull", "--ff-only", "origin", "main"])?;

    let exe_path = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| repo_dir.join("bacode-studio.exe").display().to_string());
    let bat_path = std::env::temp_dir().join("barcode_studio_self_update.bat");
    let script = format!(
        "@echo off\r\ncd /d \"{}\"\r\ntimeout /t 1 /nobreak >nul\r\ncall \"update.bat\"\r\nif errorlevel 1 (\r\n  echo.\r\n  echo [ERROR] Update build failed.\r\n  pause\r\n  exit /b 1\r\n)\r\nstart \"\" \"{}\"\r\n",
        repo_dir.display(),
        exe_path
    );
    fs::write(&bat_path, script).map_err(|e| format!("Failed to write updater script: {}", e))?;

    std::process::Command::new("cmd")
        .args(["/C", "start", "Barcode Studio Update", "cmd", "/C"])
        .arg(&bat_path)
        .spawn()
        .map_err(|e| format!("Failed to launch updater: {}", e))?;

    Ok("Updating and rebuilding Barcode Studio...".into())
}

fn def_drag_format() -> String { "svg".into() }
fn def_hotfolder() -> String {
    let local_base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let hf = local_base.join("BacodeStudio").join("Hotfolder");
    let _ = fs::create_dir_all(&hf);
    hf.display().to_string()
}
fn def_true() -> bool { true }
fn def_theme() -> String { "light".into() }
fn def_win_w() -> f64 { 1180.0 }
fn def_win_h() -> f64 { 760.0 }
fn def_dpi() -> f64 { 600.0 }
fn def_font() -> String { "Default".into() }
fn def_tab() -> String { "content".into() }
fn def_cat() -> String { "All".into() }
fn def_zoom() -> f64 { 3.5 }
fn def_language() -> String { "th".into() }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct AppSettings {
    #[serde(default = "def_drag_format")]
    drag_format: String,
    #[serde(default = "def_hotfolder")]
    hotfolder_path: String,
    #[serde(default = "def_true")]
    auto_clean_hotfolder: bool,
    #[serde(default = "def_true")]
    remember_history: bool,
    #[serde(default)]
    auto_copy_on_drag: bool,
    #[serde(default = "def_theme")]
    theme: String,
    #[serde(default = "def_win_w")]
    window_width: f64,
    #[serde(default = "def_win_h")]
    window_height: f64,
    #[serde(default)]
    window_x: Option<i32>,
    #[serde(default)]
    window_y: Option<i32>,
    #[serde(default)]
    window_maximized: bool,
    #[serde(default = "def_dpi")]
    default_dpi: f64,
    #[serde(default = "def_font")]
    default_font: String,
    #[serde(default = "def_tab")]
    active_tab: String,
    #[serde(default = "def_cat")]
    gallery_category: String,
    #[serde(default = "def_zoom")]
    zoom: f64,
    #[serde(default = "def_true")]
    auto_fit: bool,
    #[serde(default = "def_language")]
    language: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            drag_format: def_drag_format(),
            hotfolder_path: def_hotfolder(),
            auto_clean_hotfolder: true,
            remember_history: true,
            auto_copy_on_drag: false,
            theme: def_theme(),
            window_width: def_win_w(),
            window_height: def_win_h(),
            window_x: None,
            window_y: None,
            window_maximized: false,
            default_dpi: def_dpi(),
            default_font: def_font(),
            active_tab: def_tab(),
            gallery_category: def_cat(),
            zoom: def_zoom(),
            auto_fit: true,
            language: def_language(),
        }
    }
}

const UI_HTML: &str = include_str!("ui.html");

fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("BacodeStudio");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn presets_file_path() -> PathBuf {
    app_data_dir().join("presets.json")
}

fn history_file_path() -> PathBuf {
    app_data_dir().join("history.json")
}

fn settings_file_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

fn load_settings() -> AppSettings {
    let path = settings_file_path();
    if let Ok(bytes) = fs::read(&path) {
        if let Ok(s) = serde_json::from_slice::<AppSettings>(&bytes) {
            let _ = fs::create_dir_all(&s.hotfolder_path);
            return s;
        }
    }
    let def = AppSettings::default();
    save_settings_to_disk(&def);
    def
}

fn save_settings_to_disk(s: &AppSettings) {
    let _ = fs::create_dir_all(&s.hotfolder_path);
    let path = settings_file_path();
    if let Ok(json) = serde_json::to_vec_pretty(s) {
        let _ = fs::write(path, json);
    }
}

fn load_presets() -> Vec<SavedPreset> {
    let path = presets_file_path();
    if let Ok(bytes) = fs::read(&path) {
        if let Ok(list) = serde_json::from_slice::<Vec<SavedPreset>>(&bytes) {
            return list;
        }
    }
    Vec::new()
}

fn save_presets_to_disk(list: &[SavedPreset]) {
    let path = presets_file_path();
    if let Ok(json) = serde_json::to_vec_pretty(list) {
        let _ = fs::write(path, json);
    }
}

fn load_history() -> HashMap<String, BarcodeConfig> {
    let path = history_file_path();
    if let Ok(bytes) = fs::read(&path) {
        if let Ok(map) = serde_json::from_slice::<HashMap<String, BarcodeConfig>>(&bytes) {
            return map;
        }
    }
    HashMap::new()
}

fn save_history_to_disk(map: &HashMap<String, BarcodeConfig>) {
    let path = history_file_path();
    if let Ok(json) = serde_json::to_vec_pretty(map) {
        let _ = fs::write(path, json);
    }
}

fn make_app_icon() -> Option<Icon> {
    let ico = include_bytes!("../assets/app.ico");
    if ico.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut chosen: Option<(u32, usize)> = None;
    for i in 0..count {
        let base = 6 + i * 16;
        if base + 16 > ico.len() {
            break;
        }
        let w = if ico[base] == 0 { 256 } else { ico[base] as u32 };
        let offset = u32::from_le_bytes([ico[base + 12], ico[base + 13], ico[base + 14], ico[base + 15]]) as usize;
        if w == 48 {
            chosen = Some((w, offset));
            break;
        }
        if chosen.is_none() {
            chosen = Some((w, offset));
        }
    }
    let (w, offset) = chosen?;
    let pixel_start = offset + 40; // skip BITMAPINFOHEADER
    let pixel_len = (w * w * 4) as usize;
    if pixel_start + pixel_len > ico.len() {
        return None;
    }
    let dib = &ico[pixel_start..pixel_start + pixel_len];
    let mut rgba = vec![0u8; pixel_len];
    for y in 0..w as usize {
        let src_row = (w as usize - 1 - y) * (w as usize) * 4;
        let dst_row = y * (w as usize) * 4;
        for x in 0..w as usize {
            let s = src_row + x * 4;
            let d = dst_row + x * 4;
            rgba[d] = dib[s + 2];     // R
            rgba[d + 1] = dib[s + 1]; // G
            rgba[d + 2] = dib[s];     // B
            rgba[d + 3] = dib[s + 3]; // A
        }
    }
    Icon::from_rgba(rgba, w, w).ok()
}

fn build_json_response<T: Serialize>(payload: &T) -> Response<Cow<'static, [u8]>> {
    let bytes = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", "application/json; charset=utf-8")
        .header("Access-Control-Allow-Origin", "*")
        .header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        .header("Access-Control-Allow-Headers", "Content-Type")
        .body(Cow::Owned(bytes))
        .unwrap()
}

fn evaluate_render(cfg: &BarcodeConfig) -> RenderResponse {
    match encoders::build_geometry(cfg) {
        Ok(geom) => {
            let svg = render::render_svg(&geom, cfg);
            let dpi = cfg.resolution_dpi.clamp(72.0, 2400.0);
            let pw = ((geom.width_mm * dpi / 25.4).round() as u32).max(1);
            let ph = ((geom.height_mm * dpi / 25.4).round() as u32).max(1);
            let fixed = encoders::auto_fix_for(cfg);
            RenderResponse {
                ok: true,
                svg,
                width_mm: geom.width_mm,
                height_mm: geom.height_mm,
                pixel_width: pw,
                pixel_height: ph,
                normalized_data: geom.normalized_data,
                warning: geom.warning,
                error: None,
                can_fix: fixed.is_some(),
                fixed_data: fixed,
                density_info: geom.density_info,
            }
        }
        Err(err) => {
            let fixed = encoders::auto_fix_for(cfg);
            RenderResponse {
                ok: false,
                svg: String::new(),
                width_mm: 0.0,
                height_mm: 0.0,
                pixel_width: 0,
                pixel_height: 0,
                normalized_data: String::new(),
                warning: None,
                error: Some(err),
                can_fix: fixed.is_some(),
                fixed_data: fixed,
                density_info: None,
            }
        }
    }
}

fn sanitize_filename(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "barcode".into()
    } else {
        out.chars().take(60).collect()
    }
}

fn write_export_bytes(path: &PathBuf, format: &str, cfg: &BarcodeConfig) -> Result<models::PrepressReport, String> {
    let geom = encoders::build_geometry(cfg)?;
    let report = render::inspect_export(&geom, cfg, format);
    match format {
        "svg" => {
            let svg = render::render_svg(&geom, cfg);
            fs::write(path, svg.as_bytes()).map_err(|e| e.to_string())?;
        }
        "pdf" => {
            let pdf = render::render_pdf(&geom, cfg);
            fs::write(path, pdf).map_err(|e| e.to_string())?;
        }
        "eps" => {
            let eps = render::render_eps(&geom, cfg);
            fs::write(path, eps.as_bytes()).map_err(|e| e.to_string())?;
        }
        _ => {
            let png = render::render_png(&geom, cfg)?;
            fs::write(path, png).map_err(|e| e.to_string())?;
        }
    }
    Ok(report)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportReq {
    format: String,
    config: BarcodeConfig,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavePresetReq {
    title: String,
    config: BarcodeConfig,
}

#[derive(Deserialize)]
struct DeletePresetReq {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchExportReq {
    items: Vec<String>,
    format: String,
    config: BarcodeConfig,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchSvgReq {
    items: Vec<String>,
    config: BarcodeConfig,
}

fn run_cli(args: &[String]) -> i32 {
    let mut sym = "code-128".to_string();
    let mut data = "0696-S509989".to_string();
    let mut out_path: Option<PathBuf> = None;
    let mut dpi = 300.0f64;
    let mut self_test = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--self-test" => {
                self_test = true;
                i += 1;
            }
            "--symbology" | "-s" if i + 1 < args.len() => {
                sym = args[i + 1].clone();
                i += 2;
            }
            "--data" | "-d" if i + 1 < args.len() => {
                data = args[i + 1].clone();
                i += 2;
            }
            "--dpi" if i + 1 < args.len() => {
                dpi = args[i + 1].parse().unwrap_or(300.0);
                i += 2;
            }
            "--out" | "-o" if i + 1 < args.len() => {
                out_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--help" | "-h" => {
                println!(
                    "Barcode Studio 1.0 (Rust)\nUsage:\n  bacode-studio.exe                       Launch desktop GUI\n  bacode-studio.exe -s code-128 -d DATA -o out.png [--dpi 300]\n  bacode-studio.exe --self-test           Verify all 43 barcode standards"
                );
                return 0;
            }
            _ => i += 1,
        }
    }

    if self_test {
        let syms = all_symbologies();
        for meta in &syms {
            let mut cfg = BarcodeConfig::default();
            cfg.symbology = meta.id.clone();
            cfg.data = meta.default_data.clone();
            cfg.addon = meta.default_addon.clone();
            let geom = match encoders::build_geometry(&cfg) {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("FAIL [{}]: {}", meta.id, e);
                    return 1;
                }
            };
            if geom.bars.is_empty() || geom.width_mm <= 0.0 || geom.height_mm <= 0.0 {
                eprintln!("FAIL [{}]: empty geometry", meta.id);
                return 1;
            }
            let svg = render::render_svg(&geom, &cfg);
            if !svg.starts_with("<svg") {
                eprintln!("FAIL [{}]: invalid SVG", meta.id);
                return 1;
            }
        }
        // Also verify PNG, PDF, and EPS exporters
        let cfg = BarcodeConfig::default();
        let geom = encoders::build_geometry(&cfg).unwrap();
        let png = render::render_png(&geom, &cfg).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let pdf = render::render_pdf(&geom, &cfg);
        assert!(pdf.starts_with(b"%PDF-1.4"));
        let eps = render::render_eps(&geom, &cfg);
        assert!(eps.starts_with("%!PS-Adobe-3.0 EPSF-3.0"));
        let rep = audit::run_audit(&cfg, "pdf");
        if !rep.release_gate.blocking_findings.is_empty() {
            eprintln!("AUDIT_FAIL: {:?}", rep.release_gate.blocking_findings);
            return 1;
        }
        println!(
            "SELF_TEST_OK: All {} symbologies + SVG/PNG/PDF/EPS + 9-Role Audit ({} roles, 0 blocking) verified.",
            syms.len(),
            rep.agents.len()
        );
        return 0;
    }

    if let Some(path) = out_path {
        let mut cfg = BarcodeConfig::default();
        cfg.symbology = sym;
        cfg.data = data;
        cfg.resolution_dpi = dpi;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("png")
            .to_lowercase();
        if let Err(e) = write_export_bytes(&path, &ext, &cfg) {
            eprintln!("Export failed: {}", e);
            return 1;
        }
        println!("Saved {}", path.display());
        return 0;
    }

    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--read") {
        if screen_reader::forward_context_command_to_running_instance(true) {
            return;
        }
        launch_gui(Some(true));
        return;
    }
    if args.iter().any(|a| a == "--create-clipboard") {
        if screen_reader::forward_context_command_to_running_instance(false) {
            return;
        }
        launch_gui(Some(false));
        return;
    }
    if !args.is_empty() {
        let code = run_cli(&args);
        std::process::exit(code);
    }
    launch_gui(None);
}

#[inline(never)]
fn acquire_single_instance_or_focus_existing() -> Option<windows::Win32::Foundation::HANDLE> {
    use windows::core::w;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };

    unsafe {
        let handle = CreateMutexW(None, false, w!("Local\\BacodeStudioSingleInstanceMutex")).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(hwnd) = FindWindowW(None, w!("Barcode Studio")) {
                if !hwnd.is_invalid() {
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    } else {
                        let _ = ShowWindow(hwnd, SW_SHOW);
                    }
                    let _ = SetForegroundWindow(hwnd);
                }
            }
            return None;
        }
        Some(handle)
    }
}

#[inline(never)]
fn launch_gui(startup_context_read: Option<bool>) {
    let Some(_single_instance_guard) = acquire_single_instance_or_focus_existing() else {
        return;
    };
    let presets_state = Arc::new(Mutex::new(load_presets()));
    let history_state = Arc::new(Mutex::new(load_history()));
    let settings_state = Arc::new(Mutex::new(load_settings()));

    let init_settings = settings_state.lock().unwrap().clone();
    let w_clamped = init_settings.window_width.clamp(780.0, 3840.0);
    let h_clamped = init_settings.window_height.clamp(560.0, 2160.0);

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy_for_read = event_loop.create_proxy();
    let proxy_for_create = event_loop.create_proxy();
    let proxy_for_tray = event_loop.create_proxy();
    let (tray_tx, tray_rx) = std::sync::mpsc::channel();
    screen_reader::spawn_tray_and_hotkeys(tray_tx);
    std::thread::spawn(move || {
        while let Ok(act) = tray_rx.recv() {
            let ev = match act {
                screen_reader::TrayAction::Read => UserEvent::ContextRead,
                screen_reader::TrayAction::Create => UserEvent::ContextCreate(None),
                screen_reader::TrayAction::Focus => UserEvent::FocusWindow,
                screen_reader::TrayAction::Quit => UserEvent::QuitApp,
            };
            let _ = proxy_for_tray.send_event(ev);
        }
    });
    let mut wb = WindowBuilder::new()
        .with_title("Barcode Studio")
        .with_inner_size(LogicalSize::new(w_clamped, h_clamped))
        .with_min_inner_size(LogicalSize::new(780.0, 560.0))
        .with_maximized(init_settings.window_maximized)
        .with_visible(startup_context_read.is_none())
        .with_window_icon(make_app_icon());

    if let (Some(wx), Some(wy)) = (init_settings.window_x, init_settings.window_y) {
        if (-32000..=16000).contains(&wx) && (-32000..=16000).contains(&wy) {
            wb = wb.with_position(LogicalPosition::new(wx, wy));
        }
    }

    let window = Arc::new(wb.build(&event_loop).expect("Failed to create native window"));
    let window_for_handler = Arc::clone(&window);

    let presets_for_handler = Arc::clone(&presets_state);
    let history_for_handler = Arc::clone(&history_state);
    let settings_for_handler = Arc::clone(&settings_state);
    let settings_for_loop = Arc::clone(&settings_state);

    let webview = WebViewBuilder::new()
        .with_asynchronous_custom_protocol("bacode".into(), move |_webview_id, req: Request<Vec<u8>>, responder| {
            if req.method() == "OPTIONS" {
                responder.respond(build_json_response(&serde_json::json!({ "ok": true })));
                return;
            }

            let path = req.uri().path().trim_matches('/').to_string();
            let body = req.body().clone();

            match path.as_str() {
                "" | "index.html" => {
                    let resp = Response::builder()
                        .status(StatusCode::OK)
                        .header("Content-Type", "text/html; charset=utf-8")
                        .body(Cow::Borrowed(UI_HTML.as_bytes()))
                        .unwrap();
                    responder.respond(resp);
                }
                "init" => {
                    let syms = all_symbologies();
                    let presets = presets_for_handler.lock().unwrap().clone();
                    let history = history_for_handler.lock().unwrap().clone();
                    let mut thumbs: HashMap<String, String> = HashMap::with_capacity(syms.len() + presets.len());

                    for s in &syms {
                        let cfg = if let Some(saved) = history.get(&s.id) {
                            saved.clone()
                        } else {
                            let mut c = BarcodeConfig::default();
                            c.symbology = s.id.clone();
                            c.data = s.default_data.clone();
                            c.addon = s.default_addon.clone();
                            c
                        };
                        if let Ok(geom) = encoders::build_geometry(&cfg) {
                            thumbs.insert(s.id.clone(), render::render_svg(&geom, &cfg));
                        }
                    }
                    for p in &presets {
                        if let Ok(geom) = encoders::build_geometry(&p.config) {
                            thumbs.insert(p.id.clone(), render::render_svg(&geom, &p.config));
                        }
                    }

                    let brand_logos: HashMap<String, String> = render::all_brand_logo_svgs()
                        .into_iter()
                        .map(|(k, v)| (k.to_string(), v))
                        .collect();

                    responder.respond(build_json_response(&serde_json::json!({
                        "symbologies": syms,
                        "brandLogos": brand_logos,
                        "presets": presets,
                        "history": history,
                        "settings": *settings_for_handler.lock().unwrap(),
                        "thumbs": thumbs,
                        "appInfo": {
                            "version": env!("CARGO_PKG_VERSION"),
                            "buildDate": env!("BACODE_BUILD_DATE"),
                            "author": "tonwtch",
                            "github": "https://github.com/hokpeephokpeep/Barcode-beta",
                            "appSvg": fs::read_to_string("assets/app.svg").unwrap_or_else(|_| include_str!("../assets/app.svg").to_string())
                        }
                    })));
                }
                "render" => {
                    let resp = match serde_json::from_slice::<BarcodeConfig>(&body) {
                        Ok(cfg) => {
                            let res = evaluate_render(&cfg);
                            if res.ok && res.error.is_none() && settings_for_handler.lock().unwrap().remember_history {
                                let mut hist = history_for_handler.lock().unwrap();
                                hist.insert(cfg.symbology.clone(), cfg);
                                save_history_to_disk(&hist);
                            }
                            build_json_response(&res)
                        }
                        Err(e) => build_json_response(&serde_json::json!({
                            "ok": false,
                            "error": format!("Invalid config payload: {}", e)
                        })),
                    };
                    responder.respond(resp);
                }
                "fix" => {
                    let resp = match serde_json::from_slice::<BarcodeConfig>(&body) {
                        Ok(cfg) => {
                            let fixed = encoders::auto_fix_for(&cfg);
                            build_json_response(&serde_json::json!({ "fixedData": fixed }))
                        }
                        Err(_) => build_json_response(&serde_json::json!({ "fixedData": null })),
                    };
                    responder.respond(resp);
                }
                "save-preset" => {
                    let resp = if let Ok(req_data) = serde_json::from_slice::<SavePresetReq>(&body) {
                        let mut list = presets_for_handler.lock().unwrap();
                        let id = format!(
                            "preset-{}",
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_millis())
                                .unwrap_or(1)
                        );
                        list.push(SavedPreset {
                            id: id.clone(),
                            title: req_data.title,
                            config: req_data.config,
                        });
                        save_presets_to_disk(&list);
                        build_json_response(&serde_json::json!({
                            "ok": true,
                            "savedId": id,
                            "presets": *list
                        }))
                    } else {
                        build_json_response(&serde_json::json!({ "ok": false }))
                    };
                    responder.respond(resp);
                }
                "delete-preset" => {
                    let resp = if let Ok(req_data) = serde_json::from_slice::<DeletePresetReq>(&body) {
                        let mut list = presets_for_handler.lock().unwrap();
                        list.retain(|p| p.id != req_data.id);
                        save_presets_to_disk(&list);
                        build_json_response(&serde_json::json!({
                            "ok": true,
                            "presets": *list
                        }))
                    } else {
                        build_json_response(&serde_json::json!({ "ok": false }))
                    };
                    responder.respond(resp);
                }
                "copy-png" => {
                    let resp = match serde_json::from_slice::<BarcodeConfig>(&body) {
                        Ok(mut cfg) => {
                            cfg.resolution_dpi = cfg.resolution_dpi.max(900.0);
                            match encoders::build_geometry(&cfg) {
                                Ok(geom) => {
                                    let (rgba, pw, ph) = render::rasterize_rgba(&geom, &cfg);
                                match arboard::Clipboard::new() {
                                    Ok(mut cb) => {
                                        let img = arboard::ImageData {
                                            width: pw as usize,
                                            height: ph as usize,
                                            bytes: Cow::Owned(rgba),
                                        };
                                        match cb.set_image(img) {
                                            Ok(_) => build_json_response(&serde_json::json!({ "ok": true })),
                                            Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e.to_string() })),
                                        }
                                    }
                                    Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e.to_string() })),
                                }
                            }
                            Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e })),
                            }
                        }
                        Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e.to_string() })),
                    };
                    responder.respond(resp);
                }
                "copy-svg" => {
                    let resp = match serde_json::from_slice::<BarcodeConfig>(&body) {
                        Ok(cfg) => match encoders::build_geometry(&cfg) {
                            Ok(geom) => {
                                let svg = render::render_svg(&geom, &cfg);
                                match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(svg)) {
                                    Ok(_) => build_json_response(&serde_json::json!({ "ok": true })),
                                    Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e.to_string() })),
                                }
                            }
                            Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e })),
                        },
                        Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e.to_string() })),
                    };
                    responder.respond(resp);
                }
                "batch-svgs" => {
                    let resp = match serde_json::from_slice::<BatchSvgReq>(&body) {
                        Ok(req_data) => {
                            let mut svgs = Vec::new();
                            for item in req_data.items.iter().take(200) {
                                let mut c = req_data.config.clone();
                                c.data = item.clone();
                                if encoders::build_geometry(&c).is_err() {
                                    if let Some(fixed) = encoders::auto_fix_for(&c) {
                                        c.data = fixed;
                                    }
                                }
                                if let Ok(g) = encoders::build_geometry(&c) {
                                    svgs.push(render::render_svg(&g, &c));
                                }
                            }
                            build_json_response(&serde_json::json!({ "ok": true, "svgs": svgs }))
                        }
                        Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e.to_string() })),
                    };
                    responder.respond(resp);
                }
                "export" => {
                    let win_for_dlg = Arc::clone(&window_for_handler);
                    std::thread::spawn(move || {
                        let resp = match serde_json::from_slice::<ExportReq>(&body) {
                            Ok(req_data) => {
                                let ext = req_data.format.to_lowercase();
                                let default_name = format!(
                                    "{}_{}.{}",
                                    req_data.config.symbology,
                                    sanitize_filename(&req_data.config.data),
                                    ext
                                );
                                let filter_label = match ext.as_str() {
                                    "svg" => "SVG Vector",
                                    "pdf" => "PDF Vector",
                                    "eps" => "Encapsulated PostScript",
                                    _ => "PNG Image",
                                };
                                let picked = rfd::FileDialog::new()
                                    .set_parent(win_for_dlg.as_ref())
                                    .set_file_name(&default_name)
                                    .add_filter(filter_label, &[ext.as_str()])
                                    .save_file();

                                if let Some(path) = picked {
                                    match write_export_bytes(&path, &ext, &req_data.config) {
                                        Ok(report) => build_json_response(&serde_json::json!({
                                            "ok": true,
                                            "savedPath": path.display().to_string(),
                                            "prepress": report
                                        })),
                                        Err(e) => build_json_response(&serde_json::json!({
                                            "ok": false,
                                            "error": e
                                        })),
                                    }
                                } else {
                                    build_json_response(&serde_json::json!({ "ok": false }))
                                }
                            }
                            Err(e) => build_json_response(&serde_json::json!({
                                "ok": false,
                                "error": e.to_string()
                            })),
                        };
                        responder.respond(resp);
                    });
                }
                "audit" => {
                    let resp = match serde_json::from_slice::<ExportReq>(&body) {
                        Ok(req_data) => {
                            let report = audit::run_audit(&req_data.config, &req_data.format);
                            build_json_response(&serde_json::json!({
                                "ok": true,
                                "report": report
                            }))
                        }
                        Err(e) => build_json_response(&serde_json::json!({
                            "ok": false,
                            "error": e.to_string()
                        })),
                    };
                    responder.respond(resp);
                }
                "batch-export" => {
                    let win_for_dlg = Arc::clone(&window_for_handler);
                    std::thread::spawn(move || {
                        let resp = match serde_json::from_slice::<BatchExportReq>(&body) {
                            Ok(req_data) => {
                                let ext = req_data.format.to_lowercase();
                                if let Some(folder) = rfd::FileDialog::new().set_parent(win_for_dlg.as_ref()).pick_folder() {
                                    let mut count = 0usize;
                                    for (idx, item) in req_data.items.iter().enumerate() {
                                        let mut c = req_data.config.clone();
                                        c.data = item.clone();
                                        if encoders::build_geometry(&c).is_err() {
                                            if let Some(fixed) = encoders::auto_fix_for(&c) {
                                                c.data = fixed;
                                            }
                                        }
                                        let fname = format!(
                                            "{:04}_{}.{}",
                                            idx + 1,
                                            sanitize_filename(&c.data),
                                            ext
                                        );
                                        let dest = folder.join(fname);
                                        if write_export_bytes(&dest, &ext, &c).is_ok() {
                                            count += 1;
                                        }
                                    }
                                    build_json_response(&serde_json::json!({
                                        "ok": true,
                                        "exportedCount": count,
                                        "folder": folder.display().to_string()
                                    }))
                                } else {
                                    build_json_response(&serde_json::json!({ "ok": false }))
                                }
                            }
                            Err(e) => build_json_response(&serde_json::json!({
                                "ok": false,
                                "error": e.to_string()
                            })),
                        };
                        responder.respond(resp);
                    });
                }
                "save-settings" => {
                    let resp = match serde_json::from_slice::<AppSettings>(&body) {
                        Ok(mut new_s) => {
                            // Preserve native window geometry managed by the OS event loop
                            let cur = settings_for_handler.lock().unwrap().clone();
                            new_s.window_width = cur.window_width;
                            new_s.window_height = cur.window_height;
                            new_s.window_x = cur.window_x;
                            new_s.window_y = cur.window_y;
                            new_s.window_maximized = cur.window_maximized;
                            save_settings_to_disk(&new_s);
                            *settings_for_handler.lock().unwrap() = new_s.clone();
                            build_json_response(&serde_json::json!({ "ok": true, "settings": new_s }))
                        }
                        Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e.to_string() })),
                    };
                    responder.respond(resp);
                }
                "reset-settings" => {
                    #[derive(Deserialize)]
                    struct ResetReq {
                        #[serde(default)]
                        scope: Option<String>,
                    }
                    let scope = serde_json::from_slice::<ResetReq>(&body)
                        .ok()
                        .and_then(|r| r.scope)
                        .unwrap_or_else(|| "all".into());
                    let def = AppSettings::default();
                    let mut cur = settings_for_handler.lock().unwrap();
                    match scope.as_str() {
                        "ui" => {
                            cur.theme = def.theme;
                            cur.language = def.language;
                            cur.gallery_category = def.gallery_category;
                            cur.active_tab = def.active_tab;
                            cur.auto_fit = def.auto_fit;
                            cur.zoom = def.zoom;
                            cur.window_width = def.window_width;
                            cur.window_height = def.window_height;
                            cur.window_x = def.window_x;
                            cur.window_y = def.window_y;
                            cur.window_maximized = def.window_maximized;
                        }
                        "setting" => {
                            cur.drag_format = def.drag_format;
                            cur.hotfolder_path = def.hotfolder_path;
                            cur.auto_clean_hotfolder = def.auto_clean_hotfolder;
                            cur.remember_history = def.remember_history;
                            cur.auto_copy_on_drag = def.auto_copy_on_drag;
                            cur.default_dpi = def.default_dpi;
                            cur.default_font = def.default_font;
                        }
                        "preset" => {
                            let mut hist = history_for_handler.lock().unwrap();
                            hist.clear();
                            save_history_to_disk(&hist);
                        }
                        _ => {
                            *cur = def;
                            let mut hist = history_for_handler.lock().unwrap();
                            hist.clear();
                            save_history_to_disk(&hist);
                        }
                    }
                    save_settings_to_disk(&cur);
                    let out = cur.clone();
                    drop(cur);
                    responder.respond(build_json_response(&serde_json::json!({
                        "ok": true,
                        "scope": scope,
                        "settings": out
                    })));
                }
                "pick-logo" => {
                    let win_for_dlg = Arc::clone(&window_for_handler);
                    std::thread::spawn(move || {
                        let picked = rfd::FileDialog::new()
                            .set_parent(win_for_dlg.as_ref())
                            .add_filter(
                                "Logo Files (JPG, PNG, AI, SVG, EPS)",
                                &["jpg", "jpeg", "png", "ai", "svg", "eps"],
                            )
                            .pick_file();
                        let resp = if let Some(path) = picked {
                            let label = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("Custom Logo")
                                .to_string();
                            match prepare_custom_logo(&path) {
                                Ok(logo_path) => build_json_response(&serde_json::json!({
                                    "ok": true,
                                    "logo": logo_path,
                                    "label": label
                                })),
                                Err(err) => build_json_response(&serde_json::json!({
                                    "ok": false,
                                    "error": err
                                })),
                            }
                        } else {
                            build_json_response(&serde_json::json!({ "ok": false, "cancelled": true }))
                        };
                        responder.respond(resp);
                    });
                }
                "pick-hotfolder" => {
                    let win_for_dlg = Arc::clone(&window_for_handler);
                    let settings_clone = Arc::clone(&settings_for_handler);
                    std::thread::spawn(move || {
                        let resp = if let Some(folder) = rfd::FileDialog::new().set_parent(win_for_dlg.as_ref()).pick_folder() {
                            let mut s = settings_clone.lock().unwrap();
                            s.hotfolder_path = folder.display().to_string();
                            save_settings_to_disk(&s);
                            build_json_response(&serde_json::json!({ "ok": true, "settings": *s }))
                        } else {
                            build_json_response(&serde_json::json!({ "ok": false }))
                        };
                        responder.respond(resp);
                    });
                }
                "open-hotfolder" => {
                    let path = settings_for_handler.lock().unwrap().hotfolder_path.clone();
                    let _ = fs::create_dir_all(&path);
                    let _ = std::process::Command::new("explorer.exe").arg(&path).spawn();
                    responder.respond(build_json_response(&serde_json::json!({ "ok": true })));
                }
                "open-url" => {
                    #[derive(Deserialize)]
                    struct UrlReq { url: String }
                    let ok = if let Ok(req) = serde_json::from_slice::<UrlReq>(&body) {
                        if req.url.starts_with("https://") {
                            std::process::Command::new("explorer.exe").arg(&req.url).spawn().is_ok()
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    responder.respond(build_json_response(&serde_json::json!({ "ok": ok })));
                }
                "check-update" => {
                    std::thread::spawn(move || {
                        let resp = match check_git_update() {
                            Ok(info) => build_json_response(&info),
                            Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e })),
                        };
                        responder.respond(resp);
                    });
                }
                "apply-update" => {
                    std::thread::spawn(move || {
                        let resp = match apply_git_update_and_rebuild() {
                            Ok(msg) => {
                                std::thread::spawn(|| {
                                    std::thread::sleep(std::time::Duration::from_millis(300));
                                    std::process::exit(0);
                                });
                                build_json_response(&serde_json::json!({ "ok": true, "message": msg }))
                            }
                            Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e })),
                        };
                        responder.respond(resp);
                    });
                }
                "lookup-metadata" => {
                    #[derive(Deserialize)]
                    struct LookupReq {
                        symbology: String,
                        data: String,
                    }
                    match serde_json::from_slice::<LookupReq>(&body) {
                        Ok(req) => {
                            std::thread::spawn(move || {
                                let res = lookup::lookup_barcode_metadata(&req.symbology, &req.data);
                                responder.respond(build_json_response(&res));
                            });
                        }
                        Err(e) => {
                            responder.respond(build_json_response(&serde_json::json!({
                                "ok": false,
                                "error": format!("Invalid lookup payload: {}", e)
                            })));
                        }
                    }
                }
                "context-read" => {
                    let p_read = proxy_for_read.clone();
                    std::thread::spawn(move || {
                        let initial_hwnd = screen_reader::get_foreground_hwnd_raw();
                        let _ = p_read.send_event(UserEvent::MinimizeWindow);
                        std::thread::sleep(std::time::Duration::from_millis(240));
                        let res = screen_reader::capture_and_decode_from_hwnd(initial_hwnd);
                        let _ = p_read.send_event(UserEvent::FocusWindow);
                        let resp = match res {
                            Ok(Some((sym, data))) if sym == "__ocr__" => {
                                let matches = find_compatible_symbologies(&data);
                                build_json_response(&serde_json::json!({
                                    "ok": true,
                                    "ocr": true,
                                    "data": data,
                                    "matches": matches
                                }))
                            }
                            Ok(Some((sym, data))) => build_json_response(&serde_json::json!({
                                "ok": true,
                                "symbology": sym,
                                "data": data
                            })),
                            Ok(None) => build_json_response(&serde_json::json!({ "ok": false, "cancelled": true })),
                            Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e })),
                        };
                        responder.respond(resp);
                    });
                }
                "context-create" => {
                    #[derive(Deserialize)]
                    struct CreateReq { data: Option<String> }
                    let req_data = serde_json::from_slice::<CreateReq>(&body)
                        .ok()
                        .and_then(|r| r.data)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    let p_create = proxy_for_create.clone();
                    std::thread::spawn(move || {
                        let text = req_data.or_else(screen_reader::grab_selection_or_clipboard);
                        let _ = p_create.send_event(UserEvent::FocusWindow);
                        let resp = if let Some(data) = text {
                            let matches = find_compatible_symbologies(&data);
                            build_json_response(&serde_json::json!({
                                "ok": true,
                                "data": data,
                                "matches": matches
                            }))
                        } else {
                            build_json_response(&serde_json::json!({
                                "ok": false,
                                "error": "No selected text or clipboard data found"
                            }))
                        };
                        responder.respond(resp);
                    });
                }
                "start-drag" => {
                    let resp = match serde_json::from_slice::<BarcodeConfig>(&body) {
                        Ok(cfg) => {
                            let s = settings_for_handler.lock().unwrap().clone();
                            let hf = PathBuf::from(&s.hotfolder_path);
                            let _ = fs::create_dir_all(&hf);

                            if s.auto_clean_hotfolder {
                                if let Ok(entries) = fs::read_dir(&hf) {
                                    for entry in entries.flatten() {
                                        let p = entry.path();
                                        if p.is_file() {
                                            let _ = fs::remove_file(p);
                                        }
                                    }
                                }
                            }

                            let ext = match s.drag_format.to_lowercase().as_str() {
                                "png" | "svg" | "pdf" | "eps" => s.drag_format.to_lowercase(),
                                _ => "svg".to_string(),
                            };
                            let fname = format!("{}_{}.{}", cfg.symbology, sanitize_filename(&cfg.data), ext);
                            let dest = hf.join(fname);
                            match write_export_bytes(&dest, &ext, &cfg) {
                                Ok(_) => {
                                    if s.auto_copy_on_drag {
                                        if let Ok(geom) = encoders::build_geometry(&cfg) {
                                            let (rgba, pw, ph) = render::rasterize_rgba(&geom, &cfg);
                                            if let Ok(mut cb) = arboard::Clipboard::new() {
                                                let _ = cb.set_image(arboard::ImageData {
                                                    width: pw as usize,
                                                    height: ph as usize,
                                                    bytes: Cow::Owned(rgba),
                                                });
                                            }
                                        }
                                    }
                                    let _ = proxy_for_read.send_event(UserEvent::StartDrag(dest.clone()));
                                    build_json_response(&serde_json::json!({
                                        "ok": true,
                                        "filePath": dest.display().to_string(),
                                        "format": ext.to_uppercase()
                                    }))
                                }
                            Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e })),
                            }
                        }
                        Err(e) => build_json_response(&serde_json::json!({ "ok": false, "error": e.to_string() })),
                    };
                    responder.respond(resp);
                }
                _ => {
                    let resp = Response::builder()
                        .status(StatusCode::NOT_FOUND)
                        .body(Cow::Borrowed(&b"Not Found"[..]))
                        .unwrap();
                    responder.respond(resp);
                }
            }
        })
        .with_url("http://bacode.localhost/")
        .build(window.as_ref())
        .expect("Failed to initialize WebView2 runtime");

    let launched_for_context = startup_context_read.is_some();
    let proxy_main = event_loop.create_proxy();
    if let Some(is_read) = startup_context_read {
        let p_start = event_loop.create_proxy();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let _ = p_start.send_event(if is_read {
                UserEvent::ContextRead
            } else {
                UserEvent::ContextCreate(None)
            });
        });
    }
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let _ = &webview;
        match event {
            Event::WindowEvent {
                event: WindowEvent::Resized(new_size),
                ..
            } => {
                let sf = window.scale_factor();
                let logical = new_size.to_logical::<f64>(sf);
                let is_max = window.is_maximized();
                let mut s = settings_for_loop.lock().unwrap();
                s.window_maximized = is_max;
                if !is_max && logical.width >= 780.0 && logical.height >= 560.0 {
                    s.window_width = logical.width;
                    s.window_height = logical.height;
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Moved(pos),
                ..
            } => {
                if !window.is_maximized() && pos.x > -30000 && pos.y > -30000 {
                    let sf = window.scale_factor();
                    let lpos = pos.to_logical::<i32>(sf);
                    let mut s = settings_for_loop.lock().unwrap();
                    s.window_x = Some(lpos.x);
                    s.window_y = Some(lpos.y);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                let s = settings_for_loop.lock().unwrap().clone();
                save_settings_to_disk(&s);
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::StartDrag(file_path)) => {
                drag::start_file_drag(&file_path);
            }
            Event::UserEvent(UserEvent::MinimizeWindow) => {
                window.set_minimized(true);
            }
            Event::UserEvent(UserEvent::FocusWindow) => {
                window.set_minimized(false);
                window.set_visible(true);
                window.set_focus();
            }
            Event::UserEvent(UserEvent::QuitApp) => {
                let s = settings_for_loop.lock().unwrap().clone();
                save_settings_to_disk(&s);
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::ContextRead) => {
                let p = proxy_main.clone();
                std::thread::spawn(move || {
                    let res = screen_reader::capture_and_decode_screen_region();
                    let _ = p.send_event(UserEvent::NativeReadResult(res));
                });
            }
            Event::UserEvent(UserEvent::NativeReadResult(res)) => {
                if launched_for_context && matches!(res, Ok(None)) {
                    *control_flow = ControlFlow::Exit;
                    return;
                }
                window.set_minimized(false);
                window.set_visible(true);
                window.set_focus();
                let payload = match res {
                    Ok(Some((sym, data))) if sym == "__ocr__" => {
                        let matches = find_compatible_symbologies(&data);
                        serde_json::json!({ "ok": true, "ocr": true, "data": data, "matches": matches })
                    }
                    Ok(Some((sym, data))) => serde_json::json!({ "ok": true, "symbology": sym, "data": data }),
                    Ok(None) => serde_json::json!({ "ok": false, "cancelled": true }),
                    Err(e) => serde_json::json!({ "ok": false, "error": e }),
                };
                let _ = webview.evaluate_script(&format!(
                    "if (window.__onNativeRead) window.__onNativeRead({});",
                    payload
                ));
            }
            Event::UserEvent(UserEvent::ContextCreate(opt_text)) => {
                let p = proxy_main.clone();
                std::thread::spawn(move || {
                    let data = opt_text
                        .or_else(screen_reader::grab_selection_or_clipboard)
                        .unwrap_or_default();
                    let matches = if data.is_empty() {
                        Vec::new()
                    } else {
                        find_compatible_symbologies(&data)
                    };
                    let _ = p.send_event(UserEvent::NativeCreateResult { data, matches });
                });
            }
            Event::UserEvent(UserEvent::NativeCreateResult { data, matches }) => {
                window.set_minimized(false);
                window.set_visible(true);
                window.set_focus();
                let payload = if data.is_empty() {
                    serde_json::json!({ "ok": false, "error": "No selected text or clipboard data found" })
                } else {
                    serde_json::json!({ "ok": true, "data": data, "matches": matches })
                };
                let _ = webview.evaluate_script(&format!(
                    "if (window.__onNativeCreate) window.__onNativeCreate({});",
                    payload
                ));
            }
            _ => {}
        }
    });
}
