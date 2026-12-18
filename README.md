# Bacode Studio (Rust Edition)

A clean-room, ultra-lightweight, blazing-fast **Barcode & 2D Code Desktop Studio** written in **Rust** (`tao` + `wry` native WebView2 + pure-Rust vector/raster barcode engine).

## Highlights

- **36 Symbologies Supported:**
  - **1D Retail:** `EAN-13`, `EAN-8`, `UPC-A`, `UPC-E`, `ISBN-13` (with `ISBN-13:` header & 2/5-digit price add-on), `National Drug Code (NDC)`
  - **1D Industrial:** `Code-128` (Auto optimal A/B/C switching & manual sets), `GS1-128` (FNC1 & Application Identifier parser), `Code-39`, `Code-93`, `Codabar`, `Interleaved 2 of 5`, `ITF-14` (with protective Bearer Bars), `Pharmacode`, `BC412`
  - **GS1 DataBar Family:** `DataBar Omnidirectional`, `DataBar Truncated`, `DataBar Stacked`, `DataBar Stacked Omnidirectional`, `DataBar Limited`, `DataBar Expanded`, `DataBar Expanded Stacked`
  - **2D Codes:** `QR Code`, `Wi-Fi QR Code`, `QR Code with vCard`, `EPC QR Code (SEPA)`, `Data Matrix (ECC 200)`, `GS1 DataMatrix`, `Aztec Code`, `PDF-417`
  - **Postal 4-State & Height-Modulated:** `Australian Post`, `Royal Mail (RM4SCC)`, `KIX Code`, `USPS OneCode (Intelligent Mail)`, `USPS Planet`, `USPS Postnet`
- **Prepress & Print-Ready Exports:**
  - **PNG** at arbitrary resolution (`72`–`2400 DPI`, default `300 DPI`) with embedded `pHYs` physical pixels-per-meter metadata and procedural anti-aliased `OCR-B` vector glyphs
  - **SVG** crisp millimeter-exact vector (`width="...mm"`, `shape-rendering="crispEdges"`)
  - **PDF 1.4** pure-Rust vector prepress document
  - **EPS** (`EPSF-3.0`) PostScript vector graphics
  - **Bar Width Adjustment (BWR)** (`-0.20` to `+0.20 mm`) for ink-spread compensation
  - **Quiet Zones & Corner Crop Marks**
- **Batch & Clipboard Workflow:**
  - Instant `Ctrl+C` copies high-DPI PNG directly to Windows clipboard
  - Drag barcode from canvas
  - Save reusable custom templates (`Presets`)
  - Batch sequence & CSV multi-barcode folder exporter + A4 multi-sticker print sheet

## CLI Mode

```powershell
# Launch Desktop Studio GUI
.\bacode-studio.exe

# Export directly from CLI
.\bacode-studio.exe -s code-128 -d "0696-S509989" -o barcode.png --dpi 300
.\bacode-studio.exe -s ean-13 -d "8857200707558" -o product.svg
.\bacode-studio.exe -s qr-code -d "https://example.org" -o qr.pdf

# Run built-in 36-standard verification test suite
.\bacode-studio.exe --self-test
```
