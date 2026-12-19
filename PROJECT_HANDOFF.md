# Bacode Studio — Project Handoff & Architecture Summary

> Purpose: Quick-start context for a new chat session in `G:\GitHub\Barcode-beta` so it does not need to re-read the entire codebase.

## 1. Repository & Build Workflow
- **Local Workspace**: `G:\GitHub\Barcode-beta`
- **GitHub Remote**: `https://github.com/hokpeephokpeep/Barcode-beta.git` (`main`)
- **Stack**: Rust (`tao` 0.38 + `wry` 0.58 WebView2, `qrcode` 0.14, `datamatrix` 0.3, `png` 0.17, `serde`, `rfd`, `arboard`, `windows`) + single-file HTML/CSS/JS frontend (`src/ui.html`) + Win32 GDI font outline extraction (`src/winfont.rs`).
- **One-Step Build, Test & EXE Update**: Run `update.bat` in the repo root after any change:
  1. `cargo test` (currently **13 unit tests** across `encoders`, `render`, and `audit`)
  2. `cargo build --release`
  3. Closes any running `bacode-studio.exe`
  4. Copies release binary to `bacode-studio.exe` and `dist\bacode-studio.exe`, and syncs `assets\logos\*.svg` to `dist\assets\logos\`
  5. Runs `.\bacode-studio.exe --self-test` (verifies all **43 symbologies**, SVG/PNG/PDF/EPS exporters, and the **9-Role Audit** with 0 blocking findings)

## 2. File Map
- `src/main.rs` — App bootstrap, WebView2 HTTP IPC (`init`, `render`, `export`, `batch-export`, `audit`, `save-preset`, `delete-preset`, `save-settings`, etc.), `--self-test`, `make_app_icon()` (reads 48×48 frame from `assets/app.ico`), `appInfo.appSvg` (reads `assets/app.svg`).
- `src/models.rs` — `BarcodeConfig`, `BarcodeGeometry` (includes `logo_box`), `PrepressReport`, and `all_symbologies()` (**43 symbologies**).
- `src/encoders/`
  - `mod.rs` — `build_geometry()`, `auto_fix_for()`, shared `gs1_fixed_ai_len()` & `validate_gs1_ai()`, and encoder unit tests.
  - `retail.rs` — EAN-13, EAN-8, UPC-A, UPC-E (with 6-digit zero-suppression validation), ISBN-13, NDC, plus check-digit calculation notices.
  - `industrial.rs` — Code 128, GS1-128, Code 39, Code 39 Full ASCII, Code 93, Code 11, Codabar, MSI/Plessey, Interleaved 2 of 5, Standard 2 of 5, ITF-14, Pharmacode, Telepen, BC412.
  - `postal.rs` — Australian Post, Japan Post, KIX, RM4SCC, USPS OneCode, USPS PLANET, USPS POSTNET.
  - `databar.rs` — GS1 DataBar (Omnidirectional, Truncated, Stacked, Stacked Omnidirectional, Limited, Expanded, Expanded Stacked).
  - `twod.rs` — QR Code (with optional center logo cutout & automatic EC Level H upgrade), Micro QR (M1–M4), Wi-Fi QR, vCard QR, EPC QR, Data Matrix, GS1 DataMatrix, Aztec, PDF417.
- `src/render.rs` —
  - `render_svg()`: groups artwork in `<g id="barcode-artwork">` containing `<rect id="barcode-background">`, `<g id="barcode-symbol">`, and optional `<g id="barcode-logo">` (loads external `assets/logos/<brand>.svg` first, falling back to `include_str!`).
  - `render_png()`: Grayscale for Print K100/grayscale, sRGB/RGBA for Online RGB workflow.
  - `render_pdf()` & `render_eps()`: Print CMYK (`0 0 0 1 k` + `/GSop` Overprint Fill, fill-only bars without strokes, opaque knockout panel drawn before overprint) vs Online RGB (`rg` / `setrgbcolor`, no overprint).
  - `inspect_export()`: produces `PrepressReport` with explicit format/contrast/transparent-background warnings.
- `src/audit.rs` — Deterministic **9-Role Audit Engine** (`run_audit`), executed in `cargo test` and `--self-test` (not exposed in the user UI).
- `build.rs` — Parses `assets/app.svg` (`viewBox`, `<rect>`, `<path>`) to generate multi-size `assets/app.ico` (16–256px) and embeds Windows icon/version resources.
- `assets/app.svg` & `assets/logos/*.svg` — App QR icon and 16 Pantone-colored brand SVG logos (`facebook`, `instagram`, `line`, `tiktok`, `youtube`, `x`, `linkedin`, `whatsapp`, `telegram`, `threads`, `wechat`, `github`, `spotify`, `google`, `google-maps`, `promptpay`).
- `doc/` — Reference specs: `barcode-generator-spec-en.docx`, `Code.txt`, `Code-Agent.txt`.

## 3. Key UI Behavior (`src/ui.html`)
- **Gallery (First Page)**:
  - Category pills: `All`, `User`, `1D Retail`, `1D Industrial`, `GS1 DataBar`, `2D Codes`, `Postal` (persists selected category in `settings.galleryCategory`).
  - Main cards show a hover-only heart button (`.card-heart`) to add/remove from `User` without duplicating cards in `All`.
  - `User` tab cards keep their original category badge, show a hover `×` button (`.preset-del`), and open a centered blurred-backdrop confirm modal (`#confirm-modal`) before removal.
  - Gallery-only footer: `©tonwtch` (non-clickable, no tooltip) on the left; `Built DD-MM-YYYY` (BE year for Thai, CE year for English) on the right.
- **Topbar Hamburger Menu**:
  - Opens on hover (click opens only, does not close); no tooltip.
  - Contains segmented pill slide switches for `รูปแบบ / Theme` (`สว่าง | มืด` / `Light | Dark`) and `ภาษา / Language` (`TH | EN`), plus `ตั้งค่า / Settings` and `เกี่ยวกับ / About`.
- **Editor**:
  - Always preselects the first inspector tab (`content`, tooltip `ข้อมูล` / `Content`) when opening.
  - Right inspector hides scrollbars and keeps `Logo` as a single row (visible for QR variants, before `Notes`).
  - Output workflow selector (`Print (CMYK)` vs `Online (RGB)`) in Style/Output tab.
- **Settings Modal**:
  - Single-screen, no scrollbar, vertical left tabs (`Drag & Drop`, `Display` / `การแสดงผล`, `About` / `เกี่ยวกับ`), `Cancel` button, and click-outside/`Esc` to cancel.
  - `Default Font` includes `Default` (automatically selects recommended font per symbology: `OCR-B` for Retail/GS1/2D, `OCR-A` for ITF-14/BC412/Code-39, `Arial` for other Industrial, `Consolas` for Postal).
